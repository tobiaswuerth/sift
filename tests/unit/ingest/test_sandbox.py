import dataclasses
import logging
import multiprocessing
import os
import shutil
import signal
import socket
import subprocess
import sys
from collections.abc import Callable, Iterator
from functools import partial
from pathlib import Path
from typing import BinaryIO, cast

import pytest

from sift.api.collections import TitleFrom
from sift.domain.text.documents import Again, Refused, stopped
from sift.ingest.feed import MOST_LOOKED_AHEAD
from sift.ingest.readers import ToRead, read_file
from sift.ingest.sandbox import (
    ENDED,
    FileReading,
    Lull,
    Patience,
    ReaderFailedError,
    Room,
    answered,
    came_to_no_end,
    out_of_memory,
    reader_processes,
    sandboxed,
    usable_cpus,
)
from tests.later import in_process
from tests.mails import mail_bytes, message, sample
from tests.sandboxed import (
    LARGE,
    CrossesAsItEnds,
    EndsWhenUnpickled,
    IdentityEndingWhenUnpickled,
    StuckWhenUnpickled,
    echoed,
    echoed_after,
    misbehaving,
    pid_or_hang,
)
from tests.waits import joined

ROOT = Path(__file__).parents[3]
WAITED_SECONDS = 60.0

PATIENT = Patience(base_seconds=120.0, bytes_a_second=1e12)
HASTY = Patience(base_seconds=2.0, bytes_a_second=1e12)
STREAM = 5 * MOST_LOOKED_AHEAD


def asked(*paths: Path | str) -> list[ToRead]:
    return [ToRead(Path(path), 10, 1 << 20, None, TitleFrom.HEADING) for path in paths]


def read(*names: str) -> Refused:
    return Refused(names[0], Again.NEVER)


def test_files_read_in_reader_processes_come_back_each_with_its_place() -> None:
    names = [f"f{n}.pdf" for n in range(12)]
    with sandboxed(echoed, PATIENT, workers=3) as reading:
        found = dict(answered(reading(asked(*names))))
    assert found == {at: read(name) for at, name in enumerate(names)}
    assert multiprocessing.active_children() == []


def test_reader_processes_take_each_file_only_once_one_of_them_is_free_to_read_it() -> None:
    pulled: list[str] = []

    def files() -> Iterator[ToRead]:
        for name in ("a.pdf", "b.pdf", "c.pdf"):
            pulled.append(name)
            yield from asked(name)

    with sandboxed(echoed, PATIENT, workers=1) as reading:
        answers = answered(reading(files()))
        first = (next(answers), list(pulled))
        rest = dict(answers)
    assert (first, rest) == (((0, read("a.pdf")), ["a.pdf"]), {1: read("b.pdf"), 2: read("c.pdf")})


def test_a_sandbox_asked_for_no_file_starts_no_reader_process() -> None:
    with sandboxed(echoed, PATIENT, workers=3) as reading:
        assert (list(reading([])), multiprocessing.active_children()) == ([], [])


def test_a_reader_that_ends_its_process_costs_its_file_alone_and_its_process_is_replaced() -> None:
    with sandboxed(misbehaving, PATIENT, workers=2) as reading:
        found = dict(answered(reading(asked("a.pdf", "crash.pdf", "b.pdf", "crash.pdf", "c.pdf"))))
        again = dict(answered(reading(asked("d.pdf"))))
    assert found == {
        0: read("a.pdf"),
        1: stopped(ENDED),
        2: read("b.pdf"),
        3: found[1],
        4: read("c.pdf"),
    }
    assert again == {0: read("d.pdf")}
    assert multiprocessing.active_children() == []


def test_a_reader_that_comes_to_no_end_is_stopped_when_its_time_is_up() -> None:
    with sandboxed(misbehaving, HASTY, workers=1) as reading:
        found = dict(answered(reading(asked("hang.pdf", "a.pdf", "b.pdf"))))
    assert found == {0: came_to_no_end(2.0), 1: read("a.pdf"), 2: read("b.pdf")}
    assert came_to_no_end(2.0).problem == "its reader came to no end in 2 seconds"
    assert multiprocessing.active_children() == []


@pytest.mark.parametrize(
    "first_bytes, most_reading_bytes, order",
    [(10, 20, [1, 0]), (10, 19, [0, 1]), (10, 5, [0, 1]), (0, 5, [0, 1])],
    ids=["both fit", "one more", "each more", "an empty file and one more"],
)
def test_reader_processes_take_no_more_bytes_at_once_than_the_sandbox_holds_and_a_larger_file_alone(
    first_bytes: int, most_reading_bytes: int, order: list[int]
) -> None:
    files = [dataclasses.replace(asked("hang.pdf")[0], size=first_bytes), *asked("a.pdf")]
    with sandboxed(misbehaving, HASTY, workers=2, room=Room(most_reading_bytes=most_reading_bytes)) as reading:
        found = list(answered(reading(files)))
    assert ([at for at, _ in found], dict(found)) == (order, {0: came_to_no_end(2.0), 1: read("a.pdf")})
    assert multiprocessing.active_children() == []


def test_a_file_that_fits_passes_one_waiting_for_room_which_is_read_once_room_is_made() -> None:
    files = [
        dataclasses.replace(asked(name)[0], size=size) for name, size in (("hang.pdf", 10), ("b.pdf", 15), ("a.pdf", 1))
    ]
    with sandboxed(misbehaving, HASTY, workers=2, room=Room(most_reading_bytes=20)) as reading:
        found = list(answered(reading(files)))
    assert found == [(2, read("a.pdf")), (0, came_to_no_end(2.0)), (1, read("b.pdf"))]
    assert multiprocessing.active_children() == []


def test_a_file_larger_than_the_sandbox_holds_is_read_once_room_is_made_while_small_files_keep_coming() -> None:
    order: list[int] = []

    def files() -> Iterator[ToRead]:
        yield dataclasses.replace(asked("a.pdf")[0], size=10)
        yield dataclasses.replace(asked("b.pdf")[0], size=25)
        for n in range(STREAM):
            if 1 in order:
                return
            yield dataclasses.replace(asked(f"s{n}.pdf")[0], size=1)

    with sandboxed(echoed, PATIENT, workers=2, room=Room(most_reading_bytes=20)) as reading:
        for at, _ in answered(reading(files())):
            order.append(at)
    assert order.index(1) < STREAM
    assert multiprocessing.active_children() == []


def test_reader_processes_say_so_while_no_answer_is_ready_and_once_none_was_heard_for_a_while() -> None:
    with sandboxed(misbehaving, HASTY, workers=1) as reading:
        found = list(reading(asked("hang.pdf")))
    assert (found[0], Lull.NOTHING_HEARD in found, list(answered(found))) == (
        Lull.NOTHING_READY,
        True,
        [(0, came_to_no_end(2.0))],
    )


def test_a_reader_is_given_more_time_the_larger_its_file_is() -> None:
    by_size = Patience(base_seconds=1.0, bytes_a_second=10.0)
    with sandboxed(misbehaving, by_size, workers=1) as reading:
        found = dict(answered(reading(asked("hang.pdf"))))
    assert found == {0: came_to_no_end(2.0)}
    assert multiprocessing.active_children() == []


def test_a_file_its_reader_has_no_memory_for_is_refused_alone_and_the_reader_reads_on() -> None:
    with sandboxed(misbehaving, PATIENT, workers=1) as reading:
        found = dict(answered(reading(asked("a.pdf", "balloon.pdf", "b.pdf"))))
    assert found == {0: read("a.pdf"), 1: out_of_memory(), 2: read("b.pdf")}
    assert multiprocessing.active_children() == []


def test_a_file_whose_reader_raises_is_stopped_alone_its_traceback_logged_and_the_reading_goes_on(
    caplog: pytest.LogCaptureFixture,
) -> None:
    with caplog.at_level(logging.ERROR), sandboxed(misbehaving, PATIENT, workers=1) as reading:
        found = dict(answered(reading(asked("a.pdf", "raise.pdf", "b.pdf"))))
    failed = stopped("sift failed reading it (ValueError: a reader's bug); the log holds the details")
    assert found == {0: read("a.pdf"), 1: failed, 2: read("b.pdf")}
    assert multiprocessing.active_children() == []
    (logged,) = caplog.records
    assert logged.getMessage().startswith("reading raise.pdf raised an error:\nTraceback (most recent call last):")


def test_a_reader_that_raised_with_a_thread_left_running_ends_with_its_file() -> None:
    brief = Patience(base_seconds=120.0, bytes_a_second=1e12, stop_seconds=1.0)
    with sandboxed(misbehaving, brief) as reading:
        ((_, refused),) = list(answered(reading(asked("linger.pdf"))))
    assert isinstance(refused, Refused)
    assert (refused.again, "its thread left running" in refused.problem) == (Again.NEXT_RELEASE, True)
    assert multiprocessing.active_children() == []


def test_a_process_ended_with_any_exit_code_costs_its_file_alone() -> None:
    with sandboxed(misbehaving, PATIENT, workers=1) as reading:
        found = dict(answered(reading(asked("exit1.pdf", "a.pdf"))))
    assert found == {0: stopped(ENDED), 1: read("a.pdf")}


@pytest.mark.skipif(sys.platform == "win32", reason="a Windows pipe takes a message whole")
def test_a_reader_that_ends_its_process_while_it_answers_costs_its_file_at_once() -> None:
    with sandboxed(misbehaving, HASTY, workers=1) as reading:
        found = dict(answered(reading(asked("cut.pdf", "a.pdf"))))
    assert found == {0: stopped(ENDED), 1: read("a.pdf")}


def test_an_answer_larger_than_sift_takes_is_refused_as_the_file_s_problem() -> None:
    with sandboxed(misbehaving, PATIENT, workers=1, room=Room(most_answer_bytes=LARGE // 2)) as reading:
        ((at, found),) = list(answered(reading(asked("large.pdf"))))
    assert isinstance(found, Refused)
    assert (at, found.problem.endswith("bytes, more than the 5,000 sift takes from one file")) == (0, True)


def _ended(pid: int) -> None:
    (child,) = [each for each in multiprocessing.active_children() if each.pid == pid]
    child.kill()
    joined(child, WAITED_SECONDS)


def test_a_reader_process_that_ends_while_it_waits_is_replaced() -> None:
    with sandboxed(pid_or_hang, HASTY, workers=2) as reading:
        answers = answered(reading(asked("hang.pdf", "a.pdf")))
        at, first = next(answers)
        assert isinstance(first, Refused)
        _ended(int(first.problem))
        rest = dict(answers)
        again = dict(answered(reading(asked("b.pdf", "c.pdf"))))
    assert (at, rest, sorted(again)) == (1, {0: came_to_no_end(2.0)}, [0, 1])
    assert multiprocessing.active_children() == []


def test_files_given_to_reader_processes_that_ended_meanwhile_are_given_to_others() -> None:
    with sandboxed(echoed, PATIENT, workers=2) as reading:
        first = dict(answered(reading(asked("a.pdf", "b.pdf"))))
        for child in multiprocessing.active_children():
            _ended(child.pid or 0)
        again = dict(answered(reading(asked("c.pdf", "d.pdf"))))
    assert (first, again) == ({0: read("a.pdf"), 1: read("b.pdf")}, {0: read("c.pdf"), 1: read("d.pdf")})


def test_a_file_whose_reader_processes_end_twice_before_they_begin_it_ends_the_reading() -> None:
    doomed = ToRead(Path("a.pdf"), 10, 1 << 20, IdentityEndingWhenUnpickled(1, 1), TitleFrom.HEADING)
    with (
        pytest.raises(ReaderFailedError, match=r"reader processes ended twice before they began reading a\.pdf"),
        sandboxed(echoed, PATIENT) as reading,
    ):
        _ = list(reading([doomed]))
    assert multiprocessing.active_children() == []


class InterruptError(Exception):
    pass


def interrupting(calls: int) -> Callable[[], float]:
    made: list[int] = []

    def clock() -> float:
        made.append(1)
        if len(made) == calls:
            raise InterruptError
        return 0.0

    return clock


def test_waiting_for_reader_processes_to_start_returns_to_python_every_second() -> None:
    stuck = partial(echoed_after, StuckWhenUnpickled(multiprocessing.get_context("spawn").Event().wait))
    late = Patience(start_seconds=30.0)
    with pytest.raises(InterruptError), sandboxed(stuck, late, clock=interrupting(5)) as reading:
        _ = list(reading(asked("a.pdf")))
    assert multiprocessing.active_children() == []


def _left_unsaid(said: BinaryIO) -> bytes:
    try:
        return said.read()
    except ConnectionResetError:
        return b""


def test_reader_processes_end_with_the_process_that_started_them() -> None:
    with socket.create_server(("127.0.0.1", 0)) as server:
        server.settimeout(WAITED_SECONDS)
        address = cast("tuple[str, int]", server.getsockname())
        started = subprocess.Popen([sys.executable, "-m", "tests.orphaning", str(address[1])], cwd=ROOT)
        connection = server.accept()[0]
        with connection, connection.makefile("rb") as said:
            connection.settimeout(WAITED_SECONDS)
            pid = int(said.readline())
            started.kill()
            _ = started.wait(WAITED_SECONDS)
            try:
                left = _left_unsaid(said)
            except TimeoutError:
                os.kill(pid, signal.SIGTERM)
                raise
    assert left == b""


@pytest.mark.parametrize("cpus, made", [(1, 1), (2, 1), (8, 7), (64, 30), (None, 1)])
def test_reader_processes_are_one_less_than_the_cpus_this_process_may_use(cpus: int | None, made: int) -> None:
    assert reader_processes(30, cpus) == made
    assert 1 <= usable_cpus() <= (os.cpu_count() or 1)


def _left_early(reading: FileReading) -> None:
    for _ in reading(asked("hang.pdf", "a.pdf")):
        raise KeyError


def test_leaving_the_reading_early_stops_its_processes_at_once() -> None:
    with pytest.raises(KeyError), sandboxed(misbehaving, PATIENT, workers=2) as reading:
        _left_early(reading)
    assert multiprocessing.active_children() == []


def test_a_reader_process_that_ends_as_it_starts_ends_the_reading() -> None:
    ending = partial(echoed_after, EndsWhenUnpickled())
    with (
        pytest.raises(ReaderFailedError, match="ended as it started, exit code 3"),
        sandboxed(ending, PATIENT) as reading,
    ):
        _ = list(reading(asked("a.pdf")))
    assert multiprocessing.active_children() == []


def test_a_reader_process_that_does_not_start_in_its_time_ends_the_reading() -> None:
    stuck = partial(echoed_after, StuckWhenUnpickled(multiprocessing.get_context("spawn").Event().wait))
    late = Patience(start_seconds=1.0)
    with pytest.raises(ReaderFailedError, match="did not start in 1 seconds"), sandboxed(stuck, late) as reading:
        _ = list(reading(asked("a.pdf")))
    assert multiprocessing.active_children() == []


def test_reader_processes_end_together(tmp_path: Path) -> None:
    readers = reader_processes(2, usable_cpus())
    crossing = partial(echoed_after, CrossesAsItEnds(multiprocessing.get_context("spawn").Barrier(readers), tmp_path))
    with sandboxed(crossing, Patience(stop_seconds=20.0), workers=2) as reading:
        found = dict(answered(reading(asked("a.pdf", "b.pdf"))))
    assert (found, len(list(tmp_path.iterdir()))) == ({0: read("a.pdf"), 1: read("b.pdf")}, readers)
    assert multiprocessing.active_children() == []


def test_a_sandbox_of_no_reader_process_is_refused() -> None:
    with pytest.raises(ValueError, match="one at least"), sandboxed(echoed, PATIENT, workers=0):
        pass


def test_documents_and_mail_read_in_reader_processes_are_what_they_are_read_as_here(tmp_path: Path) -> None:
    for extension in (".pdf", ".docx"):
        _ = shutil.copy(sample(extension), tmp_path / f"pigments{extension}")
    attached = [("contract.pdf", sample(".pdf").read_bytes(), "application/pdf")]
    (tmp_path / "offer.eml").write_bytes(mail_bytes(message(headers={"Subject": "Offer"}, attachments=attached)))
    (tmp_path / "broken.pdf").write_bytes(b"%PDF-1.4 the rest is missing")
    files = asked(*sorted(tmp_path.iterdir()), tmp_path / "gone.pdf")
    with in_process() as reading:
        here = dict(answered(reading(files)))
    with sandboxed(read_file, PATIENT, workers=2) as reading:
        there = dict(answered(reading(files)))
    assert there == here
    assert [type(here[at]).__name__ for at in sorted(here)] == [
        "Refused",
        "FileRead",
        "FileRead",
        "FileRead",
        "Refused",
    ]
