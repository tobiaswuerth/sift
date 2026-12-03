import multiprocessing
from collections.abc import Iterable, Iterator
from functools import partial
from pathlib import Path

import pytest

from sift.domain.text.documents import Outcome
from sift.ingest.readers import ToRead
from sift.ingest.sandbox import (
    PATIENCE,
    Lull,
    Patience,
    Reply,
    Room,
    answered,
    came_to_no_end,
    plainly,
    reader_processes,
    sandboxed,
    usable_cpus,
)
from tests.sandboxed import alone_or_hanging_once, hanging_once, misbehaving
from tests.unit.ingest.sandboxes import HASTY_THEN_PATIENT, PATIENT, STEPPED, asked, read, sized, stepped

ROOM = Room(most_reading_bytes=20)


def _pulling(names: Iterable[str], pulled: list[str]) -> Iterator[ToRead]:
    for name in names:
        pulled.append(name)
        yield from asked(name)


def _tried(folder: Path) -> list[str]:
    return sorted(each.name for each in folder.iterdir())


def test_a_file_whose_reader_hangs_only_the_first_time_is_read_on_its_second_try_once(tmp_path: Path) -> None:
    pulled: list[str] = []
    with sandboxed(plainly(partial(hanging_once, tmp_path)), HASTY_THEN_PATIENT, workers=1) as reading:
        answers = answered(reading(_pulling(("hang.pdf", "a.pdf", "b.pdf"), pulled)))
        first = (next(answers), list(pulled))
        rest = list(answers)
    assert (first, rest) == (((0, read("hang.pdf")), ["hang.pdf"]), [(1, read("a.pdf")), (2, read("b.pdf"))])
    assert _tried(tmp_path) == ["hang.pdf"]
    assert multiprocessing.active_children() == []


def test_a_file_whose_reader_hangs_both_times_is_given_up_once_after_its_time_and_the_shorter_second() -> None:
    now = [0.0]
    with sandboxed(plainly(misbehaving), STEPPED, workers=1, clock=lambda: now[0]) as reading:
        found = stepped(reading(sized(("hang.pdf", 0))), now)
    assert found == [(20.0, (0, came_to_no_end(10.0, 5.0)))]
    assert came_to_no_end(10.0, 5.0).problem == (
        "its reader came to no end in 10 seconds, nor in 5 seconds when tried again"
    )
    assert multiprocessing.active_children() == []


def test_files_whose_readers_are_all_overdue_at_once_as_the_clock_jumps_are_tried_again_and_read(
    tmp_path: Path,
) -> None:
    readers = reader_processes(2, usable_cpus())

    def jumping() -> float:
        return 1e6 * (len(_tried(tmp_path)) // readers)

    with sandboxed(plainly(partial(hanging_once, tmp_path)), PATIENT, workers=2, clock=jumping) as reading:
        found = dict(answered(reading(asked("hang0.pdf", "hang1.pdf"))))
    assert found == {0: read("hang0.pdf"), 1: read("hang1.pdf")}
    assert _tried(tmp_path) == ["hang0.pdf", "hang1.pdf"]
    assert multiprocessing.active_children() == []


def test_files_waiting_are_read_before_a_hung_file_is_tried_again(tmp_path: Path) -> None:
    files = sized(("hang.pdf", 10), ("b.pdf", 15))
    with sandboxed(plainly(partial(hanging_once, tmp_path)), HASTY_THEN_PATIENT, workers=2, room=ROOM) as reading:
        found = list(answered(reading(files)))
    assert found == [(1, read("b.pdf")), (0, read("hang.pdf"))]
    assert multiprocessing.active_children() == []


def test_a_file_tried_again_is_read_beside_no_more_bytes_than_the_sandbox_holds(tmp_path: Path) -> None:
    beside = multiprocessing.get_context("spawn").Event()
    files = sized(("hang.pdf", 10), ("s1.pdf", 5), ("s2.pdf", 5), ("alone.pdf", 15))
    reader = partial(alone_or_hanging_once, tmp_path, beside)
    by_size = Patience(base_seconds=2.0, bytes_a_second=5.0)
    with sandboxed(plainly(reader), by_size, workers=3, room=ROOM) as reading:
        found = list(answered(reading(files)))
    assert (found[-2:], dict(found)) == (
        [(3, read("alone.pdf")), (0, read("hang.pdf"))],
        {at: read(file.path.name) for at, file in enumerate(files)},
    )
    assert multiprocessing.active_children() == []


def _first_kept(answers: Iterable[Reply[Outcome] | Lull], kept: list[Reply[Outcome]]) -> None:
    for each in answered(answers):
        kept.append(each)
        raise KeyError


def test_leaving_the_reading_while_a_file_waits_for_its_second_try_leaves_no_reader_process(tmp_path: Path) -> None:
    kept: list[Reply[Outcome]] = []
    files = sized(("hang.pdf", 10), ("b.pdf", 15))
    with (
        pytest.raises(KeyError),
        sandboxed(plainly(partial(hanging_once, tmp_path)), HASTY_THEN_PATIENT, workers=2, room=ROOM) as reading,
    ):
        _first_kept(reading(files), kept)
    assert (kept, _tried(tmp_path)) == ([(1, read("b.pdf"))], ["hang.pdf"])
    assert multiprocessing.active_children() == []


def test_a_file_tried_again_has_a_shorter_time_with_the_same_more_for_its_size() -> None:
    assert [PATIENCE.seconds(1_000_000), PATIENCE.seconds(1_000_000, again=True)] == [610.0, 130.0]
