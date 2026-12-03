import gc
import shutil
import tracemalloc
from collections.abc import Generator, Iterable, Iterator
from contextlib import contextmanager
from functools import partial
from pathlib import Path
from typing import cast

import pytest

from sift.api.collections import AddCollection
from sift.api.embedding import EmbedCollections
from sift.api.events import Event, FilesKept, Finished, Noted, Phase, PhaseDone, PhaseStarted
from sift.api.indexing import IndexCollections, Indexed
from sift.app.collections import add
from sift.app.embedding import embed
from sift.app.filing import Limits, Readers
from sift.app.indexing import index
from sift.domain.text.documents import Conversion, Converted, FileRead, Outcome
from sift.domain.text.notes import FRONT_MATTER_TOO_LONG, MOST_HEAD
from sift.ingest.files import CHANGED, Identity, pieces_of
from sift.ingest.readers import ToRead, read_file
from sift.ingest.sandbox import FileReading, Lull, plainly
from sift.storage.catalog import known_collections
from sift.storage.database import Batches
from sift.storage.documents import stored
from sift.storage.store import read_store
from sift.storage.vector_meta import left
from tests.files import write
from tests.homes import quiet, text_of, unreadable_files
from tests.later import LATER, in_process, later, reading
from tests.mails import sample
from tests.models import Hashed

SMALL = Limits(most_file_bytes=2000)
TOO_LARGE = "sift reads documents of at most 2,000 bytes; split the file"


@pytest.fixture
def home(tmp_path: Path) -> Path:
    return tmp_path / "home"


@pytest.fixture
def notes(tmp_path: Path, home: Path) -> Path:
    root = tmp_path / "notes"
    write(root / "rl.md", "# Reward shaping\n\nReward shaping speeds up learning.\n")
    write(root / "plain.txt", "plain text\n")
    write(root / "robots" / "brush.md", "# Brush\n\nSee [[rl]].\n")
    add(home, AddCollection(str(root)))
    return root


def indexed(home: Path, limits: Limits = SMALL, readers: Readers = LATER, said: list[Event] | None = None) -> Indexed:
    heard: list[Event] = [] if said is None else said
    (result,) = index(home, IndexCollections(), heard.append, limits, readers).collections
    assert isinstance(result.outcome, Indexed)
    return result.outcome


def test_a_document_larger_than_sift_reads_is_left_out_until_it_changes(home: Path, notes: Path) -> None:
    shutil.copy(sample(".docx"), notes / "huge.docx")
    assert indexed(home) == Indexed(files=4, added=3, changed=0, removed=0, unreadable=1)
    assert [(each.path, each.problem) for each in unreadable_files(home)] == [
        ("huge.docx", f"36,749 bytes: {TOO_LARGE}")
    ]
    said: list[Event] = []
    assert indexed(home, said=said) == Indexed(files=4, added=0, changed=0, removed=0, unreadable=1)
    assert (PhaseStarted(Phase.READ, 0) in said, said[-1]) == (True, Finished(0, 0, 0, 1))


def test_a_document_grown_too_large_loses_its_documents(home: Path, notes: Path) -> None:
    shutil.copy(sample(".pdf"), notes / "a.pdf")
    indexed(home)
    shutil.copy(sample(".docx"), notes / "a.pdf")
    assert indexed(home) == Indexed(files=4, added=0, changed=0, removed=1, unreadable=1)


def test_a_document_grown_too_large_after_the_scan_is_read_no_further_than_the_limit(home: Path, notes: Path) -> None:
    shutil.copy(sample(".pdf"), notes / "a.pdf")
    asked: list[int] = []

    def grown(_path: Path, most: int, _scanned: Identity | None) -> bytes:
        asked.append(most)
        return b"x" * (most + 1)

    assert indexed(home, readers=Readers(files=reading(whole=grown), clock=later)).unreadable == 1
    assert asked == [2000]
    assert [each.problem for each in unreadable_files(home)] == [f"2,001 bytes: {TOO_LARGE}"]


def test_a_note_swapped_after_the_scan_is_not_read_but_read_again_at_the_next_index(
    home: Path, notes: Path, tmp_path: Path
) -> None:
    other = write(tmp_path / "other.md", "# Elsewhere\n\nswapped in\n")

    @contextmanager
    def swapped(path: Path, scanned: Identity | None) -> Generator[Iterable[bytes]]:
        if path.name == "rl.md":
            other.replace(path)
        with pieces_of(path, scanned) as parts:
            yield parts

    assert indexed(home, readers=Readers(pieces=swapped, clock=later)) == Indexed(
        files=3, added=2, changed=0, removed=0, unreadable=1
    )
    assert [(each.path, each.problem) for each in unreadable_files(home)] == [("rl.md", CHANGED)]
    assert indexed(home) == Indexed(files=3, added=1, changed=0, removed=0, unreadable=0)
    assert (notes / "rl.md").read_text(encoding="utf-8").startswith("# Elsewhere")


def test_a_note_that_cannot_be_read_to_its_end_keeps_what_it_held_and_is_read_again(home: Path, notes: Path) -> None:
    indexed(home)
    write(notes / "rl.md", "# Reward shaping\n\nChanged.\n")

    @contextmanager
    def broken(path: Path, scanned: Identity | None) -> Generator[Iterable[bytes]]:
        def parts() -> Iterable[bytes]:
            yield b"# Reward"
            raise OSError(5, "the drive went away")

        with pieces_of(path, scanned):
            yield parts()

    assert indexed(home, readers=Readers(pieces=broken, clock=later)).unreadable == 1
    assert text_of(home, "notes/rl.md") == "# Reward shaping\n\nReward shaping speeds up learning.\n"
    assert indexed(home) == Indexed(files=3, added=0, changed=1, removed=0, unreadable=0)


def _kept_note(home: Path) -> tuple[int, int]:
    (one,) = known_collections(home)
    with read_store(one.store, one.id) as transaction:
        found = stored(transaction, "rl.md")
        assert found is not None
        return found.id, left(transaction)


def test_a_note_touched_but_unchanged_is_left_as_it_was_its_vectors_too(home: Path, notes: Path) -> None:
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())
    identity, unembedded = _kept_note(home)
    write(notes / "rl.md", "# Reward shaping\n\nReward shaping speeds up learning.\n")
    assert indexed(home) == Indexed(files=3, added=0, changed=0, removed=0, unreadable=0)
    assert _kept_note(home) == (identity, unembedded) == (identity, 0)


def _read_peak(home: Path, limits: Limits) -> int:
    phases: list[Phase] = []
    peaks: dict[Phase, int] = {}

    def measured(event: Event) -> None:
        match event:
            case PhaseStarted():
                phases.append(event.phase)
                tracemalloc.reset_peak()
            case PhaseDone():
                peaks[phases[-1]] = tracemalloc.get_traced_memory()[1]
            case _:
                pass

    tracemalloc.start()
    try:
        index(home, IndexCollections(), measured, limits, LATER)
    finally:
        tracemalloc.stop()
    return peaks[Phase.READ]


@pytest.mark.parametrize("ending", ["\n", " "])
def test_a_note_of_any_size_is_read_and_replaced_in_memory_its_size_does_not_raise(
    home: Path, notes: Path, ending: str
) -> None:
    line = "Reward shaping speeds up learning, and brushes paint strokes." + ending
    text = "# Large\n\n" + line * ((12 << 20) // len(line)) + "the last word is ultramarine\n"
    (notes / "large.md").write_text(text, encoding="utf-8")
    small = Batches(tokens_a_segment=50_000, postings_a_merge=1000, bytes_a_merge=64 << 10, chunks_a_settle=2000)
    assert _read_peak(home, Limits(batches=small)) < 16 << 20
    (notes / "large.md").write_text(text + "and then cobalt\n", encoding="utf-8")
    assert _read_peak(home, Limits(batches=small)) < 16 << 20
    assert text_of(home, "notes/large.md").endswith("ultramarine\nand then cobalt\n")


def _wordy(_raw: bytes, _name: str) -> Conversion:
    return Converted("# Paper\n\n" + "words " * 50)


def _counted(home: Path) -> int:
    (one,) = known_collections(home)
    with read_store(one.store, one.id) as transaction:
        return sum(stored(transaction, f"p{n}.pdf") is not None for n in range(3))


def test_files_read_are_written_once_their_text_passes_what_a_write_holds(tmp_path: Path, home: Path) -> None:
    root = tmp_path / "papers"
    for n in range(3):
        write(root / f"p{n}.pdf", f"%PDF-1.4 paper {n}")
    add(home, AddCollection(str(root)))
    seen: list[int] = []

    @contextmanager
    def watched() -> Generator[FileReading]:
        with in_process(plainly(partial(read_file, converting=_wordy))) as read:

            def each(asked: Iterable[ToRead]) -> Iterator[tuple[int, Outcome] | Lull]:
                for found in read(asked):
                    seen.append(_counted(home))
                    yield found

            yield each

    limits = Limits(most_characters_a_write=100)
    assert indexed(home, limits, Readers(clock=later, files=watched)).added == 3
    assert seen == [0, 1, 2]


def _large(_raw: bytes, _name: str) -> Conversion:
    return Converted("# Large paper\n\n" + "words " * 70_000)


def _large_read_alive() -> int:
    gc.collect()
    held = [each for each in cast("list[object]", gc.get_objects()) if type(each) is FileRead]
    return sum(any(document.title == "Large paper" for document in each.documents) for each in held)


def test_files_written_are_let_go_however_many_a_batch_holds(tmp_path: Path, home: Path) -> None:
    root = tmp_path / "papers"
    for n in range(12):
        write(root / f"p{n}.pdf", f"%PDF-1.4 paper {n}")
    add(home, AddCollection(str(root)))
    seen: list[int] = []

    @contextmanager
    def watched() -> Generator[FileReading]:
        with in_process(plainly(partial(read_file, converting=_large))) as read:

            def each(asked: Iterable[ToRead]) -> Iterator[tuple[int, Outcome] | Lull]:
                for found in read(asked):
                    seen.append(_large_read_alive())
                    yield found

            yield each

    assert indexed(home, Limits(most_characters_a_write=100_000), Readers(clock=later, files=watched)).added == 12
    assert max(seen) <= 3


@pytest.mark.parametrize(
    "limits, kept",
    [
        (Limits(most_files_a_write=1, most_bytes_a_write=1), [1, 2, 3, 4, 5]),
        (Limits(first_files_a_write=1, most_files_a_write=2), [1, 3, 5]),
        (Limits(first_files_a_write=1, most_bytes_a_write=40), [1, 3, 5]),
        (Limits(first_files_a_write=9, most_files_a_write=9, most_bytes_a_write=32), [1, 3, 5]),
    ],
    ids=["a file a write", "files a write", "bytes a write", "bytes up to the most"],
)
def test_the_readers_are_given_every_document_in_one_stream_however_little_a_write_holds(
    tmp_path: Path, home: Path, limits: Limits, kept: list[int]
) -> None:
    root = tmp_path / "papers"
    for n in range(4):
        write(root / f"p{n}.pdf", f"%PDF-1.4 paper {n}")
    write(root / "note.md", "# Note")
    add(home, AddCollection(str(root)))
    given: list[int] = []

    @contextmanager
    def watched() -> Generator[FileReading]:
        with in_process(plainly(partial(read_file, converting=_wordy))) as read:

            def each(asked: Iterable[ToRead]) -> Iterator[tuple[int, Outcome] | Lull]:
                listed = list(asked)
                given.append(len(listed))
                return read(listed)

            yield each

    said: list[Event] = []
    assert indexed(home, limits, Readers(clock=later, files=watched), said).added == 5
    assert given == [4]
    assert [each.files for each in said if isinstance(each, FilesKept)] == kept


def test_a_note_whose_front_matter_is_too_long_for_fields_is_stored_and_listed_with_why(
    home: Path, notes: Path
) -> None:
    write(notes / "long.md", "---\na: " + "x" * MOST_HEAD + "\n---\n# Long\n\nA body.\n")
    said: list[Event] = []
    indexed(home, said=said)
    assert [(each.path, each.problem) for each in unreadable_files(home)] == [("long.md", FRONT_MATTER_TOO_LONG)]
    assert Noted(f"long.md: {FRONT_MATTER_TOO_LONG}") in said
    write(notes / "long.md", "---\na: short\n---\n# Long\n\nA body.\n")
    indexed(home)
    assert unreadable_files(home) == ()
