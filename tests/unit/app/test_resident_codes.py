import contextlib
import gc
import sqlite3
import threading
import weakref
from dataclasses import dataclass, replace
from functools import partial
from pathlib import Path
from typing import cast

import numpy as np
import pytest

from sift.api.embedding import EmbedCollections
from sift.api.errors import Problem
from sift.api.events import Advanced, Event, Phase, PhaseStarted
from sift.api.links import FindSimilar
from sift.api.search import SearchHybrid, SearchVectors
from sift.app.embedding import Embedding, embed
from sift.app.query import query
from sift.app.resident import CodeReads, ResidentCodes
from sift.app.searching import Watching, embedded_by, snapshot_of
from sift.app.similar import similar
from sift.app.vsearch import vsearch
from sift.domain.arrays import ints, last
from sift.domain.codec.codes import packed
from sift.ingest.files import Identity, identity_at
from sift.retrieval.vector.nearest import Coded, coded
from sift.storage.store import read_store
from sift.storage.vectors import CodesState
from tests.damage import changed
from tests.files import write
from tests.homes import home_of, indexed, notes_of, quiet
from tests.models import BROKEN, Hashed
from tests.resident import Counting, codes_by_chunk, copied, read_whole, searching
from tests.waits import joined, still_running, waited

STATE = CodesState(1, 1, 2, (), 3)


@pytest.fixture
def home(tmp_path: Path) -> Path:
    notes = {
        "notes/halo.md": "# Halo\n\nDark matter halo models.\n",
        "notes/brush.md": "# Brush\n\nA robot plans brush strokes.\n",
        "papers/shaping.md": "# Shaping\n\nReward shaping speeds up learning.\n",
    }
    return home_of(tmp_path, notes, embedded=Hashed())


def found(home: Path, counting: Counting | None = None) -> list[list[str]]:
    watching = Watching() if counting is None else Watching(codes=counting)
    return [
        [hit.id for hit in vsearch(home, SearchVectors("dark matter halo"), Hashed(), watching=watching).hits],
        [hit.id for hit in query(home, SearchHybrid("robot brush strokes"), Hashed(), watching=watching).hits],
        [hit.id for hit in similar(home, FindSimilar("notes/halo.md"), watching=watching).hits],
    ]


def test_searches_in_one_process_read_a_store_s_codes_once_and_find_what_reading_them_each_time_finds(
    home: Path,
) -> None:
    counting = Counting()
    assert found(home, counting) == found(home) == found(home, counting)
    assert sorted({str(at.store.name) for at in counting.reads}) == ["notes.sqlite", "papers.sqlite"]
    assert len(counting.reads) == 2
    assert all(at.file == identity_at(at.store) for at in counting.reads)


def test_codes_are_read_whole_again_once_another_file_lies_at_the_store_s_path(home: Path, tmp_path: Path) -> None:
    counting, store = Counting(), home / "collections" / "notes.sqlite"
    found(home, counting)
    copy = tmp_path / "copy.sqlite"
    copied(store, copy)
    assert not Path(f"{store}-wal").exists()
    copy.replace(store)
    assert found(home, counting) == found(home)
    assert [(at.store.name, kind) for at, (kind, _, _) in zip(counting.reads, counting.read, strict=True)][2:] == [
        ("notes.sqlite", "every")
    ]


def test_a_store_gone_from_its_path_while_it_is_searched_is_searched_on_its_snapshot_without_holding_its_codes(
    home: Path, tmp_path: Path
) -> None:
    counting, notes = Counting(), notes_of(home)
    with read_store(notes.store, notes.id) as transaction:
        gone = replace(notes, store=tmp_path / "gone.sqlite")
        opened = snapshot_of(gone, identity_at(notes.store), transaction, counting)
        found = embedded_by(Hashed().name, gone, transaction, counting, opened)
        assert found is not None
        assert codes_by_chunk(found.coded) == codes_by_chunk(read_whole(notes, transaction))
    assert (counting.reads, counting.held.held) == ([], {})


def test_the_codes_of_a_file_put_at_the_store_s_path_as_it_is_opened_are_read_whole_and_not_held(home: Path) -> None:
    counting, notes = Counting(), notes_of(home)
    with read_store(notes.store, notes.id) as transaction:
        before = identity_at(notes.store)
        moved = snapshot_of(notes, replace(before, inode=before.inode + 1), transaction, counting)
        found = embedded_by(Hashed().name, notes, transaction, counting, moved)
        assert found is not None
        assert codes_by_chunk(found.coded) == codes_by_chunk(read_whole(notes, transaction))
    assert (counting.reads, counting.held.held) == ([], {})


def test_codes_held_for_every_search_cannot_be_written(home: Path) -> None:
    counting = Counting()
    found(home, counting)
    for held in (kept.newest.coded for kept in counting.held.held.values()):
        for part in held.id_parts:
            with pytest.raises(ValueError, match="WRITEABLE"):
                part.values.flags.writeable = True
        assert not any(hasattr(part, "extend") for part in held.codes.parts)


def test_codes_are_read_again_once_the_store_s_vectors_change(home: Path, tmp_path: Path) -> None:
    counting = Counting()
    found(home, counting)
    write(tmp_path / "notes" / "matter.md", "# Matter\n\nDark matter, and matter again.\n")
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())
    after = found(home, counting)
    assert "notes/matter.md" in after[0]
    assert [at.store.name for at in counting.reads] == ["notes.sqlite", "papers.sqlite", "notes.sqlite"]
    assert counting.reads[0].state.changes < counting.reads[2].state.changes


def codes_in(store: Path) -> list[int]:
    with contextlib.closing(sqlite3.connect(store)) as database:
        found = database.execute("SELECT chunk FROM codes ORDER BY chunk").fetchall()
        return [chunk for (chunk,) in cast("list[tuple[int]]", found)]


def test_passages_embedded_since_are_the_only_codes_read_again_and_the_codes_held_are_the_store_s(
    home: Path, tmp_path: Path
) -> None:
    counting = Counting()
    found(home, counting)
    before = last(np.sort(counting.ids("notes.sqlite")))
    write(tmp_path / "notes" / "matter.md", "# Matter\n\nDark matter, and matter again.\n")
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())
    assert found(home, counting) == found(home)
    ((kind, start, alone),) = counting.read[2:]
    assert (kind, start > before, alone) == ("added", True, True)
    assert ints(np.sort(counting.ids("notes.sqlite"))) == codes_in(home / "collections" / "notes.sqlite")


def test_codes_are_read_whole_again_once_a_vector_is_replaced(home: Path) -> None:
    counting = Counting()
    found(home, counting)
    replaced = "UPDATE vectors SET vector = vector WHERE chunk = (SELECT min(chunk) FROM vectors)"
    changed(home / "collections" / "notes.sqlite", replaced)
    assert found(home, counting) == found(home)
    assert counting.read[2:] == [("every", 0, False)]


def test_codes_are_read_whole_again_once_a_vector_is_deleted(home: Path, tmp_path: Path) -> None:
    counting = Counting()
    found(home, counting)
    (tmp_path / "notes" / "brush.md").unlink()
    indexed(home)
    assert found(home, counting) == found(home)
    assert counting.read[2:] == [("every", 0, False)]
    assert ints(np.sort(counting.ids("notes.sqlite"))) == codes_in(home / "collections" / "notes.sqlite")


def test_a_passage_the_model_failed_on_and_embedded_later_is_the_only_code_read_again(tmp_path: Path) -> None:
    notes = {"notes/a.md": f"# A\n\nAn {BROKEN} note.\n", "notes/halo.md": "# Halo\n\nDark matter halo models.\n"}
    home, counting = home_of(tmp_path, notes, embedded=Hashed()), Counting()
    found(home, counting)
    before = last(np.sort(counting.ids("notes.sqlite")))
    embed(home, EmbedCollections(), quiet, Hashed(broken="never"))
    assert found(home, counting) == found(home)
    ((kind, start, alone),) = counting.read[1:]
    assert (kind, start > before, alone) == ("added", True, True)
    assert ints(np.sort(counting.ids("notes.sqlite"))) == codes_in(home / "collections" / "notes.sqlite")


def test_searches_while_passages_are_embedded_read_only_the_codes_of_those_that_were_waiting(tmp_path: Path) -> None:
    notes = {f"notes/n{n:02}.md": f"# N{n}\n\n{'Dark matter halo. ' * (1 + n * 7 % 11)}\n" for n in range(24)}
    home, counting, alike, phases = home_of(tmp_path, notes), Counting(), list[bool](), list[Phase]()
    vsearched = partial(vsearch, home, SearchVectors("dark matter halo", k=30), Hashed())

    def searched(event: Event) -> None:
        if isinstance(event, PhaseStarted):
            phases.append(event.phase)
        if isinstance(event, Advanced) and phases[-1:] == [Phase.EMBED]:
            held = vsearched(watching=Watching(codes=counting)).hits
            alike.append([hit.id for hit in held] == [hit.id for hit in vsearched().hits])

    embed(home, EmbedCollections(), searched, Hashed(), Embedding(chunks_a_call=2, chunks_a_read=8))
    assert len(alike) == 12
    assert all(alike)
    assert [kind for kind, _, _ in counting.read] == ["every"] + ["added"] * 11
    assert all(alone for _, _, alone in counting.read[1:])
    assert ints(np.sort(counting.ids("notes.sqlite"))) == codes_in(home / "collections" / "notes.sqlite")


def test_searches_at_once_read_each_store_s_codes_once(home: Path) -> None:
    counting, results, failures = Counting(), list[list[list[str]]](), list[BaseException]()

    def search() -> None:
        try:
            results.append(found(home, counting))
        except BaseException as error:
            failures.append(error)
            raise

    threads = [threading.Thread(target=search) for _ in range(8)]
    for thread in threads:
        thread.start()
    for thread in threads:
        joined(thread, 60)
    assert (failures, len(results), len(counting.reads)) == ([], 8, 2)
    assert all(each == results[0] for each in results)


def test_codes_held_for_one_store_are_handed_out_while_another_store_s_are_read() -> None:
    held, reading, read = ResidentCodes(), threading.Event(), threading.Event()
    codes = coded(np.arange(2, dtype=np.int64), packed(np.zeros((2, 8), np.uint8)), 64)
    assert held(searching(held, STATE), CodeReads(lambda: codes)) is codes

    def slow() -> Coded:
        reading.set()
        waited(read, 30)
        return codes

    thread = threading.Thread(target=held, args=(searching(held, STATE, Path("other.sqlite")), CodeReads(slow)))
    thread.start()
    assert reading.wait(30)
    handed: list[Coded] = []
    one = searching(held, STATE)
    beside = threading.Thread(target=lambda: handed.append(held(one, CodeReads(lambda: codes))))
    beside.start()
    joined(beside, 5)
    read.set()
    joined(thread, 30)
    assert handed == [codes]


def test_a_search_waiting_on_a_store_s_codes_takes_those_just_read() -> None:
    held, reading, read = ResidentCodes(), threading.Event(), threading.Event()
    codes = coded(np.arange(2, dtype=np.int64), packed(np.zeros((2, 8), np.uint8)), 64)
    reads: list[int] = []

    def slow() -> Coded:
        reads.append(1)
        reading.set()
        waited(read, 30)
        return codes

    one = threading.Thread(target=held, args=(searching(held, STATE), CodeReads(slow)))
    one.start()
    assert reading.wait(30)
    handed: list[Coded] = []
    at = searching(held, STATE)
    two = threading.Thread(target=lambda: handed.append(held(at, CodeReads(slow))))
    two.start()
    still_running(two, 0.2)
    read.set()
    joined(one, 30)
    joined(two, 30)
    assert (handed, reads) == ([codes], [1])


def test_codes_held_are_read_whole_again_where_those_added_cannot_be_read_alone() -> None:
    held = ResidentCodes()
    codes = coded(np.arange(2, dtype=np.int64), packed(np.zeros((2, 8), np.uint8)), 64)
    more = coded(np.arange(3, dtype=np.int64), packed(np.ones((3, 8), np.uint8)), 64)
    assert held(searching(held, STATE), CodeReads(lambda: codes)) is codes
    assert held(searching(held, CodesState(2, 2, 3, (), 3)), CodeReads(lambda: more)) is more


def test_codes_held_for_one_store_file_are_neither_handed_out_nor_extended_for_another_at_its_path() -> None:
    held, reads = ResidentCodes(), list[str]()
    codes = coded(np.arange(2, dtype=np.int64), packed(np.zeros((2, 8), np.uint8)), 64)
    more = coded(np.arange(3, dtype=np.int64), packed(np.ones((3, 8), np.uint8)), 64)

    def every() -> Coded:
        reads.append("every")
        return more

    def added(_held: Coded, _since: CodesState, _now: CodesState) -> Coded:
        reads.append("added")
        return codes

    assert held(searching(held, STATE), CodeReads(lambda: codes)) is codes
    grown = CodesState(2, 2, 3, (), 3)
    for file in (Identity(1, 2), Identity(2, 2)):
        assert held(searching(held, grown, file=file), CodeReads(every, added)) is more
    assert reads == ["every", "every"]


@dataclass(eq=False, frozen=True, slots=True, weakref_slot=True)
class Referenced(Coded):
    pass


def held_once(held: ResidentCodes, codes: Coded) -> weakref.ref[Coded]:
    first = Referenced(codes.id_parts, codes.codes, codes.width)
    assert held(searching(held, STATE), CodeReads(lambda: first)) is first
    return weakref.ref(first)


def test_codes_held_are_let_go_before_a_store_whose_vectors_were_replaced_is_read_whole() -> None:
    held, alive = ResidentCodes(), list[bool]()
    codes = coded(np.arange(2, dtype=np.int64), packed(np.zeros((2, 8), np.uint8)), 64)
    first = held_once(held, codes)

    def every() -> Coded:
        gc.collect()
        alive.append(first() is not None)
        return codes

    assert held(searching(held, CodesState(2, 2, 2, (), 3)), CodeReads(every)) is codes
    assert alive == [False]


def test_codes_held_are_let_go_when_a_newer_search_replaces_them_while_an_older_one_reads_its_own_whole() -> None:
    held, alive = ResidentCodes(), list[bool]()
    codes = coded(np.arange(2, dtype=np.int64), packed(np.zeros((2, 8), np.uint8)), 64)
    older = searching(held, CodesState(2, 2, 2, (), 3))
    first = held_once(held, codes)

    def every() -> Coded:
        assert held(searching(held, CodesState(3, 3, 2, (), 3)), CodeReads(lambda: codes)) is codes
        gc.collect()
        alive.append(first() is not None)
        return codes

    assert held(older, CodeReads(every)) is codes
    assert alive == [False]


@pytest.mark.parametrize("now", [CodesState(*counts, (), 9) for counts in ((7, 5, 4), (6, 6, 4), (6, 5, 5), (8, 6, 5))])
def test_codes_held_are_read_whole_again_for_counts_that_vectors_only_added_since_cannot_give(now: CodesState) -> None:
    held, reads = ResidentCodes(), list[str]()
    codes = coded(np.arange(4, dtype=np.int64), packed(np.zeros((4, 8), np.uint8)), 64)
    more = coded(np.arange(5, dtype=np.int64), packed(np.ones((5, 8), np.uint8)), 64)

    def every() -> Coded:
        reads.append("every")
        return more

    def added(_held: Coded, _since: CodesState, _now: CodesState) -> Coded:
        reads.append("added")
        return codes

    assert held(searching(held, CodesState(6, 5, 4, (), 9)), CodeReads(lambda: codes)) is codes
    assert held(searching(held, now), CodeReads(every, added)) is more
    assert reads == ["every"]


def test_a_code_added_of_another_length_is_damage_of_the_store_that_reading_the_codes_whole_reports(
    home: Path, tmp_path: Path
) -> None:
    counting = Counting()
    found(home, counting)
    write(tmp_path / "notes" / "matter.md", "# Matter\n\nDark matter, and matter again.\n")
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())
    damaged = "UPDATE codes SET bits = x'0102030405' WHERE chunk = (SELECT max(chunk) FROM codes)"
    changed(home / "collections" / "notes.sqlite", damaged)
    searched = vsearch(home, SearchVectors("dark matter halo"), Hashed(), watching=Watching(codes=counting))
    assert [(notice.code, notice.collection) for notice in searched.unsearched] == [(Problem.STORE_DAMAGED, "notes")]
    assert [kind for kind, _, _ in counting.read[2:]] == ["added", "every"]
