import gc
from collections.abc import Generator, Iterable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import cast

import pytest

from sift.api.collections import AddCollection
from sift.api.events import Event, FilesKept
from sift.api.indexing import IndexCollections, Indexed, Skipped
from sift.app.collections import add
from sift.app.filing import LIMITS, Limits, Readers
from sift.app.indexing import index
from sift.domain.text.documents import Conversion, Converted, Outcome
from sift.ingest.readers import ToRead, read_file
from sift.ingest.sandbox import FileReading, Lull, OpenReading
from tests.files import write
from tests.later import later, reading

HELD = "held.pdf"
NOTES = 5
TWO_A_WRITE = Limits(first_files_a_write=2, most_files_a_write=2)


def _paper(_raw: bytes, _name: str) -> Conversion:
    return Converted("# Paper\n\nwords\n")


def _kept(said: Iterable[Event]) -> list[int]:
    return [each.files for each in said if isinstance(each, FilesKept)]


def _holding(said: list[Event], seen: list[list[int]], *, stops: bool) -> OpenReading:
    @contextmanager
    def opened() -> Generator[FileReading]:
        def each(asked: Iterable[ToRead]) -> Iterator[tuple[int, Outcome] | Lull]:
            seen.append(_kept(said))
            for at, task in enumerate(asked):
                if task.path.name == HELD:
                    for _ in range(NOTES):
                        yield Lull.NOTHING_READY
                    seen.append(_kept(said))
                    if stops:
                        raise KeyboardInterrupt
                yield at, read_file(task, converting=_paper)

        yield each

    return opened


@pytest.fixture
def home(tmp_path: Path) -> Path:
    root = tmp_path / "papers"
    write(root / HELD, "%PDF-1.4 held")
    for n in range(NOTES):
        write(root / f"n{n}.md", f"# Note {n}\n")
    home = tmp_path / "home"
    add(home, AddCollection(str(root)))
    return home


def _indexed(home: Path, said: list[Event], files: OpenReading, limits: Limits = TWO_A_WRITE) -> Indexed | Skipped:
    (found,) = index(home, IndexCollections(), said.append, limits, Readers(clock=later, files=files)).collections
    return found.outcome


def test_notes_are_written_while_the_readers_hold_a_document_and_the_first_before_any_answers(home: Path) -> None:
    said: list[Event] = []
    seen: list[list[int]] = []
    found = _indexed(home, said, _holding(said, seen, stops=False))
    assert (seen, _kept(said), found) == ([[2], [2, 4, 5]], [2, 4, 5, 6], Indexed(6, 6, 0, 0, 0))


def test_an_index_stopped_while_the_readers_hold_a_document_keeps_the_notes_it_wrote(home: Path) -> None:
    said: list[Event] = []
    seen: list[list[int]] = []
    with pytest.raises(KeyboardInterrupt):
        _ = _indexed(home, said, _holding(said, seen, stops=True))
    assert (seen, _indexed(home, said, reading(converting=_paper))) == ([[2], [2, 4, 5]], Indexed(6, 1, 0, 0, 0))


def _to_read_alive() -> int:
    gc.collect()
    return sum(type(each) is ToRead for each in cast("list[object]", gc.get_objects()))


def _counting(alive: list[int]) -> OpenReading:
    @contextmanager
    def opened() -> Generator[FileReading]:
        def each(asked: Iterable[ToRead]) -> Iterator[tuple[int, Outcome] | Lull]:
            for at, task in enumerate(asked):
                alive.append(_to_read_alive())
                yield at, read_file(task, converting=_paper)

        yield each

    return opened


def test_the_readers_are_asked_for_each_document_only_as_they_take_it(home: Path) -> None:
    for n in range(20):
        write(home.parent / "papers" / f"p{n}.pdf", f"%PDF-1.4 paper {n}")
    alive: list[int] = []
    assert _indexed(home, [], _counting(alive)) == Indexed(26, 26, 0, 0, 0)
    assert alive == [1] * 21


def _falling_silent(said: list[Event], seen: list[list[int]]) -> OpenReading:
    @contextmanager
    def opened() -> Generator[FileReading]:
        def each(asked: Iterable[ToRead]) -> Iterator[tuple[int, Outcome] | Lull]:
            for at, task in enumerate(asked):
                if task.path.name == HELD:
                    for lull in Lull:
                        yield lull
                        seen.append(_kept(said))
                    raise KeyboardInterrupt
                yield at, read_file(task, converting=_paper)

        yield each

    return opened


def test_documents_that_answered_are_written_once_no_reader_said_anything_for_a_while(tmp_path: Path) -> None:
    root, home = tmp_path / "papers", tmp_path / "home"
    for name in ("a.pdf", "b.pdf", HELD):
        write(root / name, "%PDF-1.4 paper")
    add(home, AddCollection(str(root)))
    said: list[Event] = []
    seen: list[list[int]] = []
    with pytest.raises(KeyboardInterrupt):
        _ = _indexed(home, said, _falling_silent(said, seen), LIMITS)
    assert (seen, _indexed(home, said, reading(converting=_paper))) == ([[], [2]], Indexed(3, 1, 0, 0, 0))
