import itertools
import threading
from collections.abc import Callable, Collection, Iterator
from contextlib import AbstractContextManager, nullcontext
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, Protocol

from sift.api.ids import CollectionId

if TYPE_CHECKING:
    from sift.ingest.files import Identity
    from sift.retrieval.keyword.lists import DecodedLists
    from sift.retrieval.vector.nearest import Coded
    from sift.storage.vectors import CodesState


type StoreKey = tuple[Path, CollectionId]


@dataclass(frozen=True, slots=True)
class Snapshot:
    file: "Identity | None"
    state: "CodesState"
    ticket: int


@dataclass(frozen=True, slots=True)
class CodesAt:
    store: Path
    collection: CollectionId
    file: "Identity"
    state: "CodesState"
    ticket: int

    def unchanged_since(self, held: "CodesAt") -> bool:
        return self.file == held.file and self.state.unchanged_since(held.state)

    def only_added_since(self, held: "CodesAt") -> bool:
        return self.file == held.file and self.state.only_added_since(held.state)


def none_added(_held: "Coded", _since: "CodesState", _now: "CodesState", /) -> "Coded | None":
    return None


@dataclass(frozen=True, slots=True)
class CodeReads:
    every: Callable[[], "Coded"]
    added: Callable[["Coded", "CodesState", "CodesState"], "Coded | None"] = none_added


class CodeSource(Protocol):
    def fixing(self, key: StoreKey, /) -> AbstractContextManager[object]: ...

    def ticket(self) -> int: ...

    def __call__(self, at: CodesAt, reads: CodeReads, /) -> "Coded": ...


@dataclass(frozen=True, slots=True)
class ReadEachTime:
    def fixing(self, _key: StoreKey, /) -> AbstractContextManager[object]:
        return nullcontext()

    def ticket(self) -> int:
        return 0

    def __call__(self, _at: CodesAt, reads: CodeReads, /) -> "Coded":
        return reads.every()


READ_EACH_TIME = ReadEachTime()


@dataclass(frozen=True, slots=True)
class KeywordsAt:
    store: Path
    collection: CollectionId
    generation: int


class DecodedSource(Protocol):
    def __call__(self, at: KeywordsAt, /) -> "DecodedLists | None": ...


def decoded_each_search(_at: KeywordsAt, /) -> "DecodedLists | None":
    return None


@dataclass(frozen=True, slots=True)
class HeldAt:
    at: CodesAt
    coded: "Coded"

    def added(self, at: CodesAt, reads: CodeReads) -> "Coded | None":
        return reads.added(self.coded, self.at.state, at.state) if at.only_added_since(self.at) else None

    def taken(self, at: CodesAt, reads: CodeReads) -> "Coded | None":
        return self.coded if at.unchanged_since(self.at) else self.added(at, reads)


@dataclass(frozen=True, slots=True)
class Holding:
    newest: HeldAt
    before: HeldAt | None = None

    def serves(self, at: CodesAt) -> bool:
        return at.ticket < self.newest.at.ticket or at.unchanged_since(self.newest.at)

    def served(self, at: CodesAt, reads: CodeReads) -> "Coded | None":
        found = self.newest.taken(at, reads)
        return found if found is not None or self.before is None else self.before.taken(at, reads)

    def grown(self, at: CodesAt, reads: CodeReads) -> "Holding | None":
        added = self.newest.added(at, reads)
        return None if added is None else Holding(HeldAt(at, added), self.newest)


@dataclass(slots=True, eq=False)
class ResidentCodes:
    held: dict[StoreKey, Holding] = field(default_factory=dict[StoreKey, Holding])
    reading: dict[StoreKey, threading.Lock] = field(default_factory=dict[StoreKey, threading.Lock])
    fixed: dict[StoreKey, threading.Lock] = field(default_factory=dict[StoreKey, threading.Lock])
    lock: threading.Lock = field(default_factory=threading.Lock)
    tickets: Iterator[int] = field(default_factory=itertools.count)

    def ticket(self) -> int:
        with self.lock:
            return next(self.tickets)

    def _kept(self, key: StoreKey) -> Holding | None:
        with self.lock:
            return self.held.get(key)

    def _lock(self, locks: dict[StoreKey, threading.Lock], key: StoreKey) -> threading.Lock:
        with self.lock:
            return locks.setdefault(key, threading.Lock())

    def fixing(self, key: StoreKey, /) -> threading.Lock:
        return self._lock(self.fixed, key)

    def _serving(self, key: StoreKey, at: CodesAt) -> Holding | None:
        kept = self._kept(key)
        return kept if kept is not None and kept.serves(at) else None

    def _grown(self, key: StoreKey, at: CodesAt, reads: CodeReads) -> Holding | None:
        kept = self._kept(key)
        return None if kept is None else kept.grown(at, reads)

    def _stored(self, key: StoreKey, at: CodesAt, reads: CodeReads) -> "Coded":
        made = self._grown(key, at, reads)
        if made is None:
            with self.lock:
                self.held.pop(key, None)
            made = Holding(HeldAt(at, reads.every()))
        with self.lock:
            self.held[key] = made
        return made.newest.coded

    def _taken(self, key: StoreKey, at: CodesAt, reads: CodeReads) -> "Coded | None":
        serving = self._serving(key, at)
        if serving is None:
            with self._lock(self.reading, key):
                serving = self._serving(key, at)
                if serving is None:
                    return self._stored(key, at, reads)
        return serving.served(at, reads)

    def __call__(self, at: CodesAt, reads: CodeReads, /) -> "Coded":
        found = self._taken((at.store, at.collection), at, reads)
        return reads.every() if found is None else found

    def kept_only(self, searched: Collection[StoreKey]) -> None:
        with self.lock:
            for gone in self.held.keys() - searched:
                del self.held[gone]
            for locks in (self.reading, self.fixed):
                for gone in locks.keys() - searched:
                    del locks[gone]
