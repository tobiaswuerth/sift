import threading
from collections.abc import Callable
from dataclasses import dataclass, field
from functools import partial
from pathlib import Path

import numpy as np
import pytest

from sift.api.embedding import EmbedCollections
from sift.api.ids import CollectionId
from sift.api.search import SearchVectors
from sift.app.embedding import embed
from sift.app.resident import CodeReads, CodesAt, ResidentCodes, StoreKey
from sift.app.searching import Watching, identity_of_store, snapshot_of
from sift.app.vsearch import vsearch
from sift.domain.codec.codes import packed
from sift.ingest.files import identity_at
from sift.retrieval.vector.nearest import Coded, coded
from sift.storage.catalog import Collection
from sift.storage.store import read_store
from sift.storage.vectors import CodesState, codes_state
from tests.files import write
from tests.homes import home_of, indexed, notes_of, quiet
from tests.models import Hashed
from tests.resident import ONE, Counting, coded_by, codes_by_chunk, copied, fixed_now, read_whole, searching
from tests.waits import joined, waited


@pytest.fixture
def home(tmp_path: Path) -> Path:
    notes = {"notes/halo.md": "# Halo\n\nDark matter halo models.\n", "notes/disk.md": "# Disk\n\nA galactic disk.\n"}
    return home_of(tmp_path, notes, embedded=Hashed())


def more_notes(home: Path, tmp_path: Path, first: int) -> None:
    for n in range(first, first + 3):
        write(tmp_path / "notes" / f"m{n}.md", f"# M{n}\n\nDark matter halo {n}.\n")
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())


def searched(home: Path, counting: Counting) -> None:
    vsearch(home, SearchVectors("dark matter halo"), Hashed(), watching=Watching(codes=counting))


def embedded_back(home: Path, tmp_path: Path) -> None:
    for n in range(6):
        write(tmp_path / "notes" / f"m{n}.md", f"# S{n}\n\nSpiral arms of galaxy {n}.\n")
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())


def held_and_stored(counting: Counting, notes: Collection) -> tuple[dict[int, bytes], dict[int, bytes]]:
    with read_store(notes.store, notes.id) as now:
        return codes_by_chunk(counting.held.held[notes.store, notes.id].newest.coded), codes_by_chunk(
            read_whole(notes, now)
        )


def test_an_older_copy_put_over_a_store_in_place_is_read_whole_once_and_its_codes_held_are_the_store_s(
    home: Path, tmp_path: Path
) -> None:
    counting, notes, copy = Counting(), notes_of(home), tmp_path / "copy.sqlite"
    searched(home, counting)
    copied(notes.store, copy)
    for first in (0, 3):
        more_notes(home, tmp_path, first)
        searched(home, counting)
    before = identity_at(notes.store)
    copied(copy, notes.store)
    assert identity_at(notes.store) == before
    for _ in range(3):
        searched(home, counting)
    embedded_back(home, tmp_path)
    searched(home, counting)
    assert [kind for kind, _, _ in counting.read] == ["every", "added", "added", "every", "added"]
    held, stored = held_and_stored(counting, notes)
    assert held == stored


def test_a_search_opened_before_an_older_copy_is_put_over_the_store_in_place_keeps_none_of_its_codes(
    home: Path, tmp_path: Path
) -> None:
    counting, notes, copy = Counting(), notes_of(home), tmp_path / "copy.sqlite"
    searched(home, counting)
    copied(notes.store, copy)
    for first in (0, 3):
        more_notes(home, tmp_path, first)
        searched(home, counting)
    with read_store(notes.store, notes.id) as old:
        fixed = fixed_now(notes, old, counting)
        copied(copy, notes.store)
        searched(home, counting)
        assert codes_by_chunk(coded_by(notes, old, counting, fixed)) == codes_by_chunk(read_whole(notes, old))
    embedded_back(home, tmp_path)
    searched(home, counting)
    assert [kind for kind, _, _ in counting.read] == ["every", "added", "added", "every", "added", "added"]
    held, stored = held_and_stored(counting, notes)
    assert held == stored


def test_codes_grown_on_a_snapshot_taken_before_an_older_copy_is_put_over_the_store_in_place_give_way_to_the_copy_s(
    home: Path, tmp_path: Path
) -> None:
    counting, notes, copy = Counting(), notes_of(home), tmp_path / "copy.sqlite"
    searched(home, counting)
    copied(notes.store, copy)
    more_notes(home, tmp_path, 0)
    searched(home, counting)
    more_notes(home, tmp_path, 3)
    with read_store(notes.store, notes.id) as old:
        before = fixed_now(notes, old, counting)
        copied(copy, notes.store)
        with read_store(notes.store, notes.id) as restored:
            after = fixed_now(notes, restored, counting)
            coded_by(notes, old, counting, before)
            coded_by(notes, restored, counting, after)
    embedded_back(home, tmp_path)
    searched(home, counting)
    assert [kind for kind, _, _ in counting.read] == ["every", "added", "added", "every", "added"]
    held, stored = held_and_stored(counting, notes)
    assert held == stored


def test_a_copy_put_over_a_store_in_place_with_as_many_changes_as_the_codes_held_and_other_counts_is_read_whole(
    home: Path, tmp_path: Path
) -> None:
    counting, notes, copy = Counting(), notes_of(home), tmp_path / "copy.sqlite"
    searched(home, counting)
    copied(notes.store, copy)
    more_notes(home, tmp_path, 0)
    (tmp_path / "notes" / "m2.md").unlink()
    indexed(home)
    searched(home, counting)
    before = identity_at(notes.store)
    copied(copy, notes.store)
    assert identity_at(notes.store) == before
    for n in range(2):
        write(tmp_path / "notes" / f"n{n}.md", f"# N{n}\n\nSpiral arms of galaxy {n}.\n")
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())
    searched(home, counting)
    assert [at.state[:3] for at in counting.reads] == [(2, 2, 2), (6, 5, 4), (6, 6, 6)]
    assert [kind for kind, _, _ in counting.read] == ["every", "every", "every"]
    held, stored = held_and_stored(counting, notes)
    assert held == stored


@dataclass(slots=True)
class WritingOnTicket:
    write: Callable[[], None]
    counting: Counting = field(default_factory=Counting)

    def fixing(self, key: StoreKey, /) -> threading.Lock:
        return self.counting.fixing(key)

    def ticket(self) -> int:
        self.write()
        return self.counting.ticket()

    def __call__(self, at: CodesAt, reads: CodeReads, /) -> Coded:
        return self.counting(at, reads)


def test_a_search_takes_its_ticket_once_its_snapshot_is_fixed(home: Path, tmp_path: Path) -> None:
    notes, codes = notes_of(home), WritingOnTicket(partial(more_notes, home, tmp_path, 0))
    with read_store(notes.store, notes.id) as before:
        fixed = codes_state(before)
    vsearch(home, SearchVectors("dark matter halo"), Hashed(), watching=Watching(codes=codes))
    with read_store(notes.store, notes.id) as after:
        assert codes_state(after).changes > fixed.changes
    assert [at.state for at in codes.counting.reads] == [fixed]


@dataclass(slots=True)
class SeeingTheLock:
    held: ResidentCodes = field(default_factory=ResidentCodes)
    fixed: list[StoreKey] = field(default_factory=list[StoreKey])
    seen: list[bool] = field(default_factory=list[bool])

    def fixing(self, key: StoreKey, /) -> threading.Lock:
        self.fixed.append(key)
        return self.held.fixing(key)

    def ticket(self) -> int:
        self.seen.append(bool(self.fixed) and self.held.fixing(self.fixed[-1]).locked())
        return self.held.ticket()

    def __call__(self, at: CodesAt, reads: CodeReads, /) -> Coded:
        return self.held(at, reads)


def test_a_search_takes_its_ticket_while_it_holds_the_lock_its_store_alone_has(home: Path) -> None:
    codes = SeeingTheLock()
    vsearch(home, SearchVectors("dark matter halo"), Hashed(), watching=Watching(codes=codes))
    one, other = (Path("a.sqlite"), CollectionId(1)), (Path("b.sqlite"), CollectionId(2))
    held = codes.held
    assert (codes.seen, held.fixing(one) is held.fixing(one), held.fixing(one) is held.fixing(other)) == (
        [True],
        True,
        False,
    )


def test_a_search_that_fixed_its_snapshot_before_that_of_the_newest_codes_keeps_nothing_though_it_opened_after(
    home: Path, tmp_path: Path
) -> None:
    counting, notes = Counting(), notes_of(home)
    file = identity_of_store(notes.store)
    with read_store(notes.store, notes.id) as first, read_store(notes.store, notes.id) as later:
        fixed = fixed_now(notes, later, counting)
        more_notes(home, tmp_path, 0)
        newest = coded_by(notes, first, counting, snapshot_of(notes, file, first, counting))
        older = coded_by(notes, later, counting, fixed)
        assert codes_by_chunk(older) == codes_by_chunk(read_whole(notes, later))
    with read_store(notes.store, notes.id) as newer:
        assert coded_by(notes, newer, counting, fixed_now(notes, newer, counting)) is newest
    assert [kind for kind, _, _ in counting.read] == ["every", "every"]


def test_a_search_that_fixed_its_snapshot_after_that_of_the_newest_codes_keeps_its_own_though_it_opened_before(
    home: Path, tmp_path: Path
) -> None:
    counting, notes = Counting(), notes_of(home)
    file = identity_of_store(notes.store)
    with read_store(notes.store, notes.id) as first, read_store(notes.store, notes.id) as later:
        fixed = fixed_now(notes, later, counting)
        more_notes(home, tmp_path, 0)
        grown = snapshot_of(notes, file, first, counting)
        coded_by(notes, later, counting, fixed)
        newest = coded_by(notes, first, counting, grown)
        assert codes_by_chunk(newest) == codes_by_chunk(read_whole(notes, first))
    with read_store(notes.store, notes.id) as newer:
        assert coded_by(notes, newer, counting, fixed_now(notes, newer, counting)) is newest
    assert [kind for kind, _, _ in counting.read] == ["every", "added"]


def test_a_search_on_the_snapshot_before_an_embed_takes_the_codes_held_for_it_and_keeps_the_newest(
    home: Path, tmp_path: Path
) -> None:
    counting, notes = Counting(), notes_of(home)
    with read_store(notes.store, notes.id) as old:
        fixed = fixed_now(notes, old, counting)
        held = coded_by(notes, old, counting, fixed)
        more_notes(home, tmp_path, 0)
        with read_store(notes.store, notes.id) as new:
            newest = coded_by(notes, new, counting, fixed_now(notes, new, counting))
        assert coded_by(notes, old, counting, fixed) is held
        assert codes_by_chunk(held) == codes_by_chunk(read_whole(notes, old))
    with read_store(notes.store, notes.id) as newer:
        assert coded_by(notes, newer, counting, fixed_now(notes, newer, counting)) is newest
    assert [kind for kind, _, _ in counting.read] == ["every", "added"]


def test_a_search_on_a_snapshot_between_the_codes_held_before_and_the_newest_reads_only_those_added_to_it(
    home: Path, tmp_path: Path
) -> None:
    counting, notes = Counting(), notes_of(home)
    with read_store(notes.store, notes.id) as first:
        coded_by(notes, first, counting, fixed_now(notes, first, counting))
    more_notes(home, tmp_path, 0)
    with read_store(notes.store, notes.id) as old:
        fixed = fixed_now(notes, old, counting)
        more_notes(home, tmp_path, 3)
        with read_store(notes.store, notes.id) as new:
            newest = coded_by(notes, new, counting, fixed_now(notes, new, counting))
        older = coded_by(notes, old, counting, fixed)
        assert codes_by_chunk(older) == codes_by_chunk(read_whole(notes, old))
        assert len(codes_by_chunk(older)) < len(codes_by_chunk(newest))
    with read_store(notes.store, notes.id) as newer:
        assert coded_by(notes, newer, counting, fixed_now(notes, newer, counting)) is newest
    assert [kind for kind, _, _ in counting.read[1:]] == ["added", "added"]


def state(n: int) -> CodesState:
    return CodesState(n, n, n + 1, (), n + 2)


def codes_of(n: int, bits: int = 0) -> Coded:
    return coded(np.arange(n, dtype=np.int64), packed(np.full((n, 8), bits, np.uint8)), 64)


def reading(found: Coded, reads: list[str]) -> CodeReads:
    def every() -> Coded:
        reads.append("every")
        return found

    def added(_held: Coded, _since: CodesState, _now: CodesState) -> Coded:
        reads.append("added")
        return found

    return CodeReads(every, added)


def test_a_search_on_a_snapshot_older_than_those_held_reads_its_codes_whole_and_keeps_the_newest() -> None:
    held, reads = ResidentCodes(), list[str]()
    older = [searching(held, state(n)) for n in (1, 3, 2)]
    made = [codes_of(n) for n in (2, 3, 4)]
    for n, codes in zip((1, 2, 3), made, strict=True):
        assert held(searching(held, state(n)), reading(codes, reads)) is codes
    other = codes_of(2, 1)
    assert held(older[0], reading(other, reads)) is other
    assert held(older[1], reading(other, reads)) is made[2]
    assert held(older[2], reading(other, reads)) is made[1]
    assert reads == ["every", "added", "added", "every"]


def test_a_search_that_fixed_its_snapshot_before_that_of_the_newest_codes_extends_them_for_itself_alone() -> None:
    held, reads = ResidentCodes(), list[str]()
    early, first, grown = searching(held, state(3)), codes_of(2), codes_of(3)
    assert held(searching(held, state(1)), reading(first, reads)) is first
    assert held(early, reading(grown, reads)) is grown
    assert held.held[ONE, CollectionId(1)].newest.coded is first
    assert held(searching(held, state(3)), reading(grown, reads)) is grown
    assert held.held[ONE, CollectionId(1)].newest.coded is grown
    assert reads == ["every", "added", "added"]


def test_a_search_on_an_older_snapshot_does_not_wait_while_newer_codes_are_read() -> None:
    held, waiting, read = ResidentCodes(), threading.Event(), threading.Event()
    older, codes = searching(held, state(2)), codes_of(2)

    def slow(_held: Coded, _since: CodesState, _now: CodesState) -> Coded:
        waiting.set()
        waited(read, 30)
        return codes

    def at_once(_held: Coded, _since: CodesState, _now: CodesState) -> Coded:
        return codes

    for n in (1, 3):
        held(searching(held, state(n)), CodeReads(lambda: codes, at_once))
    newer = threading.Thread(target=held, args=(searching(held, state(4)), CodeReads(lambda: codes, slow)))
    newer.start()
    assert waiting.wait(30)
    handed: list[Coded] = []
    beside = threading.Thread(target=lambda: handed.append(held(older, CodeReads(lambda: codes, at_once))))
    beside.start()
    joined(beside, 5)
    read.set()
    joined(newer, 30)
    assert handed == [codes]
