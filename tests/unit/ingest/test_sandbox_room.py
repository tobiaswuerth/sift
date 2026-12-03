import dataclasses
import multiprocessing
from collections.abc import Iterator

import pytest

from sift.ingest.feed import MOST_LOOKED_AHEAD
from sift.ingest.readers import ToRead
from sift.ingest.sandbox import Room, answered, came_to_no_end, plainly, reader_processes, sandboxed, usable_cpus
from tests.sandboxed import echoed, misbehaving
from tests.unit.ingest.sandboxes import HASTY, PATIENT, asked, read

STREAM = 5 * MOST_LOOKED_AHEAD


@pytest.mark.parametrize(
    "first_bytes, most_reading_bytes, order",
    [(10, 20, [1, 0]), (10, 19, [0, 1]), (10, 5, [0, 1]), (0, 5, [0, 1])],
    ids=["both fit", "one more", "each more", "an empty file and one more"],
)
def test_reader_processes_take_no_more_bytes_at_once_than_the_sandbox_holds_and_a_larger_file_alone(
    first_bytes: int, most_reading_bytes: int, order: list[int]
) -> None:
    files = [dataclasses.replace(asked("hang.pdf")[0], size=first_bytes), *asked("a.pdf")]
    with sandboxed(plainly(misbehaving), HASTY, workers=2, room=Room(most_reading_bytes=most_reading_bytes)) as reading:
        found = list(answered(reading(files)))
    assert ([at for at, _ in found], dict(found)) == (order, {0: came_to_no_end(2.0), 1: read("a.pdf")})
    assert multiprocessing.active_children() == []


def test_a_file_that_fits_passes_one_waiting_for_room_which_is_read_once_room_is_made() -> None:
    files = [
        dataclasses.replace(asked(name)[0], size=size) for name, size in (("hang.pdf", 10), ("b.pdf", 15), ("a.pdf", 1))
    ]
    with sandboxed(plainly(misbehaving), HASTY, workers=2, room=Room(most_reading_bytes=20)) as reading:
        found = list(answered(reading(files)))
    assert found == [(2, read("a.pdf")), (0, came_to_no_end(2.0)), (1, read("b.pdf"))]
    assert multiprocessing.active_children() == []


def test_a_hung_file_holds_back_neither_one_waiting_for_room_nor_the_small_files_read_beside_it() -> None:
    sizes = (("a.pdf", 10), ("b.pdf", 15), ("hang.pdf", 10), *((f"s{n}.pdf", 1) for n in range(6)))
    files = [dataclasses.replace(asked(name)[0], size=size) for name, size in sizes]
    with sandboxed(plainly(misbehaving), HASTY, workers=2, room=Room(most_reading_bytes=20)) as reading:
        found = list(answered(reading(files)))
    assert found[-1] == (2, came_to_no_end(2.0))
    assert dict(found[:-1]) == {at: read(file.path.name) for at, file in enumerate(files) if at != 2}
    assert multiprocessing.active_children() == []


def test_a_sandbox_starts_as_many_reader_processes_as_files_fit_its_room_together_not_one_a_file_described() -> None:
    files = [dataclasses.replace(each, size=10) for each in asked("a.pdf", "b.pdf", "c.pdf", "d.pdf", "e.pdf")]
    with sandboxed(plainly(echoed), PATIENT, workers=3, room=Room(most_reading_bytes=20)) as reading:
        started = {len(multiprocessing.active_children()) for _ in answered(reading(files))}
    assert started == {min(2, reader_processes(3, usable_cpus()))}
    assert multiprocessing.active_children() == []


def test_a_sandbox_starts_the_readers_of_small_files_passing_large_ones_at_once() -> None:
    sizes = (*((f"l{n}.pdf", 15) for n in range(4)), *((f"s{n}.pdf", 1) for n in range(8)))
    files = [dataclasses.replace(asked(name)[0], size=size) for name, size in sizes]
    with sandboxed(plainly(echoed), PATIENT, workers=4, room=Room(most_reading_bytes=20)) as reading:
        started = {len(multiprocessing.active_children()) for _ in answered(reading(files))}
    assert started == {reader_processes(4, usable_cpus())}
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

    with sandboxed(plainly(echoed), PATIENT, workers=2, room=Room(most_reading_bytes=20)) as reading:
        for at, _ in answered(reading(files())):
            order.append(at)
    assert order.index(1) < STREAM
    assert multiprocessing.active_children() == []
