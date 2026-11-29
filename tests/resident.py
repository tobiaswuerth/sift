import contextlib
import sqlite3
import threading
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

from sift.api.ids import CollectionId
from sift.app.resident import READ_EACH_TIME, CodeReads, CodesAt, CodeSource, ResidentCodes, Snapshot, StoreKey
from sift.app.searching import embedded_by, identity_of_store, snapshot_of
from sift.domain.arrays import Ids, ints
from sift.domain.codec.codes import rows_of
from sift.ingest.files import Identity
from sift.retrieval.vector.nearest import Coded
from sift.storage.catalog import Collection
from sift.storage.database import Reading
from sift.storage.vectors import CodesState
from tests.counting import held_ids
from tests.models import Hashed

ONE = Path("one.sqlite")
FILE = Identity(1, 1)


@dataclass(slots=True)
class Counting:
    held: ResidentCodes = field(default_factory=ResidentCodes)
    reads: list[CodesAt] = field(default_factory=list[CodesAt])
    read: list[tuple[str, int, bool]] = field(default_factory=list[tuple[str, int, bool]])
    lock: threading.Lock = field(default_factory=threading.Lock)

    def fixing(self, key: StoreKey, /) -> threading.Lock:
        return self.held.fixing(key)

    def ticket(self) -> int:
        return self.held.ticket()

    def __call__(self, at: CodesAt, reads: CodeReads) -> Coded:
        def every() -> Coded:
            self.counted(at, ("every", 0, False))
            return reads.every()

        def added(held: Coded, since: CodesState, now: CodesState) -> Coded | None:
            self.counted(at, ("added", since.added_from, apart(held_ids(held), since)))
            return reads.added(held, since, now)

        return self.held(at, CodeReads(every, added))

    def counted(self, at: CodesAt, read: tuple[str, int, bool]) -> None:
        with self.lock:
            self.reads.append(at)
            self.read.append(read)

    def ids(self, store: str) -> Ids:
        (held,) = [kept.newest.coded for (path, _), kept in self.held.held.items() if path.name == store]
        return held_ids(held)


def searching(held: ResidentCodes, state: CodesState, store: Path = ONE, file: Identity = FILE) -> CodesAt:
    return CodesAt(store, CollectionId(1), file, state, held.ticket())


def apart(held: Ids, since: CodesState) -> bool:
    return bool(np.all(held < since.added_from)) and not np.isin(since.waiting, held).any()


def codes_by_chunk(held: Coded) -> dict[int, bytes]:
    bits, size = rows_of(held.codes, np.arange(held.codes.rows)).tobytes(), held.codes.size
    return {chunk: bits[at * size : (at + 1) * size] for at, chunk in enumerate(ints(held_ids(held)))}


def fixed_now(notes: Collection, transaction: Reading, codes: CodeSource) -> Snapshot:
    return snapshot_of(notes, identity_of_store(notes.store), transaction, codes)


def coded_by(notes: Collection, transaction: Reading, codes: CodeSource, snapshot: Snapshot) -> Coded:
    found = embedded_by(Hashed().name, notes, transaction, codes, snapshot)
    assert found is not None
    return found.coded


def read_whole(notes: Collection, transaction: Reading) -> Coded:
    return coded_by(notes, transaction, READ_EACH_TIME, fixed_now(notes, transaction, READ_EACH_TIME))


def copied(source: Path, target: Path) -> None:
    with contextlib.closing(sqlite3.connect(source)) as read, contextlib.closing(sqlite3.connect(target)) as written:
        read.backup(written)
