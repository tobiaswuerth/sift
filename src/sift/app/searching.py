import time
from collections.abc import Callable, Sequence
from contextlib import ExitStack, closing
from dataclasses import dataclass, field, replace
from functools import partial
from pathlib import Path
from typing import Protocol

import numpy as np

from sift.api.collections import Audience
from sift.api.errors import InvalidRequestError, Problem, StoreUnavailableError
from sift.api.events import Reporter
from sift.api.notices import Notice, notice_of
from sift.api.search import MOST_HITS, Options
from sift.app.collections import searchable
from sift.app.linked import LeftOut, Narrowing, condition_in, narrowing
from sift.app.loading import unreported
from sift.app.resident import (
    READ_EACH_TIME,
    CodeReads,
    CodesAt,
    CodeSource,
    DecodedSource,
    KeywordsAt,
    Snapshot,
    decoded_each_search,
)
from sift.app.ruling import RuledOut, ruled_out
from sift.app.sharing import Machines
from sift.domain.codec.codes import packed
from sift.domain.query import fields as shown
from sift.domain.query.expressions import Expression
from sift.ingest.files import Identity, identity_at
from sift.retrieval.keyword import lists
from sift.retrieval.keyword.leaves import Expired, never
from sift.retrieval.keyword.search import Prepared
from sift.retrieval.vector.nearest import Coded, coded, grown
from sift.storage.catalog import Collection
from sift.storage.database import Reading, abandon, reading
from sift.storage.keyword_lists import keyword_generation
from sift.storage.keywords import refuse_stale
from sift.storage.passing import Passing
from sift.storage.readers import Ahead, ReaderAllowance
from sift.storage.store import read_connected
from sift.storage.unusable import unavailable_if_unusable
from sift.storage.vector_meta import left, model_of, width_held
from sift.storage.vectors import (
    EMBED_REMEDY,
    CodesState,
    codes_state,
    refuse_recipe,
    resident_codes_added,
    resident_codes_of,
)

UNEMBEDDED_REMEDY = "embed the collection"
EMPTY_QUERY = "an empty query finds nothing"
OUT_OF_TIME = "not searched: the budget was spent before its vectors were read"
OUT_OF_TIME_REMEDY = "give the search more seconds, or none"

type Clock = Callable[[], float]


class ScoredChunk(Protocol):
    @property
    def chunk(self) -> int: ...

    @property
    def score(self) -> float: ...


@dataclass(frozen=True, slots=True)
class Ranked:
    found: Sequence[ScoredChunk]
    cut: bool = False
    loosened: bool = False


@dataclass(frozen=True, slots=True)
class Keywords:
    store: lists.Opened
    allowed: Passing | None
    prepared: dict[Expression, Prepared] = field(default_factory=dict[Expression, Prepared])


@dataclass(eq=False, frozen=True, slots=True)
class Vectors:
    coded: Coded
    allowed: Passing | None = None
    unembedded: int = 0
    unlike: StoreUnavailableError | None = None


@dataclass(frozen=True, slots=True)
class Wants:
    keywords: bool = False
    model: str | None = None
    vectors_required: bool = False
    codes: CodeSource = READ_EACH_TIME
    decoded: DecodedSource = decoded_each_search
    readers_ahead: ReaderAllowance | None = None


@dataclass(frozen=True, slots=True)
class Watching:
    report: Reporter = unreported
    clock: Clock = time.perf_counter
    codes: CodeSource = READ_EACH_TIME
    decoded: DecodedSource = decoded_each_search
    audience: Audience = Audience.PEOPLE
    readers_ahead: ReaderAllowance | None = None
    machines: Machines | None = None

    def wants(self, *, keywords: bool = False, model: str | None = None, vectors_required: bool = False) -> Wants:
        return Wants(keywords, model, vectors_required, self.codes, self.decoded, self.readers_ahead)


WATCHING = Watching()


@dataclass(frozen=True, slots=True, eq=False)
class Searching:
    collection: Collection
    transaction: Reading
    keywords: Keywords | None
    vectors: Vectors | None
    resources: ExitStack


class StoreLostError(Exception):
    def __init__(self, collection: str) -> None:
        super().__init__(f"the store of {collection} was lost while searched")


@dataclass(slots=True)
class Open:
    searching: list[Searching] = field(default_factory=list[Searching])
    unsearched: list[Notice] = field(default_factory=list[Notice])
    ruled_out: int = 0
    left_out: list[Notice] = field(default_factory=list[Notice])
    cut: bool = False
    expired: Expired = never

    def said(self, collection: Collection, error: StoreUnavailableError) -> None:
        self.unsearched.append(notice_of(error, collection.name))

    def dropped(self, each: Searching, error: StoreUnavailableError) -> None:
        self.searching.remove(each)
        self.said(each.collection, error)
        abandon(each.transaction)
        each.resources.close()

    def by_keywords_alone(self, each: Searching, error: StoreUnavailableError) -> None:
        allowed = None if each.vectors is None else each.vectors.allowed
        vectors = replace(no_vectors(), allowed=allowed, unlike=error)
        self.searching[self.searching.index(each)] = replace(each, vectors=vectors)
        self.left_out.append(keywords_alone(each.collection.name, error))

    def guarded[T](self, each: Searching, work: Callable[[], T]) -> T:
        try:
            with unavailable_if_unusable(each.collection.store):
                return work()
        except StoreUnavailableError as error:
            self.dropped(each, error)
            raise StoreLostError(each.collection.name) from error

    def closed(self) -> None:
        for one in list(self.searching):
            self.guarded(one, one.resources.close)

    def keyworded(self) -> list[tuple[Searching, Keywords]]:
        return [(one, one.keywords) for one in self.searching if one.keywords is not None]

    def embedded(self) -> list[tuple[Searching, Vectors]]:
        return [(one, one.vectors) for one in self.searching if one.vectors is not None]


def despite_losses[T](work: Callable[[], T]) -> T:
    while True:
        try:
            return work()
        except StoreLostError:
            continue


def _paged(request: Options) -> None:
    if request.wanted > MOST_HITS:
        asked = f"offset {request.offset:,} and k {request.k:,} ask for {request.wanted:,} results"
        said = f"{asked}, more than {MOST_HITS:,}"
        raise InvalidRequestError(said, f"ask for at most {MOST_HITS:,} results in all", "offset")
    if request.offset and request.sort is not None:
        said = "a sorted search orders the best k alone, so it has no pages"
        raise InvalidRequestError(said, "ask for more with k instead, or page without sort", "offset")
    if request.offset and request.adaptive:
        said = "an adaptive search keeps what stands out of all it finds, so it has no pages"
        raise InvalidRequestError(said, "ask for more with k instead, or page without adaptive", "offset")


def checked(request: Options) -> None:
    shown.checked(request.sort)
    _paged(request)


def expired_after(budget: float | None, clock: Clock) -> Expired:
    if budget is None:
        return never
    until = clock() + budget
    return lambda: clock() > until


def checked_query(query: str, remedy: str) -> None:
    if not query.strip():
        raise InvalidRequestError(EMPTY_QUERY, remedy, "query")


def narrowed(home: Path, request: Options, audience: Audience, left_out: LeftOut | None = None) -> Narrowing:
    return narrowing(home, request, searchable(home, request.collections, audience), audience, left_out)


def no_vectors() -> Vectors:
    return Vectors(coded(np.zeros(0, np.int64), packed(np.zeros((0, 0), np.uint8)), 0))


def _coded(transaction: Reading) -> Coded:
    ids, held = resident_codes_of(transaction)
    return coded(ids, held, width_held(transaction) or 0)


def _added(transaction: Reading, held: Coded, since: CodesState, now: CodesState) -> Coded | None:
    found = resident_codes_added(transaction, since, held.id_parts, now.vectors - since.vectors)
    return None if found is None else grown(held, *found)


def identity_of_store(store: Path) -> Identity | None:
    try:
        return identity_at(store)
    except FileNotFoundError:
        return None


def snapshot_of(one: Collection, file: Identity | None, transaction: Reading, codes: CodeSource) -> Snapshot:
    with codes.fixing((one.store, one.id)):
        state = codes_state(transaction)
        return Snapshot(file, state, codes.ticket())


def _codes_of(one: Collection, transaction: Reading, codes: CodeSource, snapshot: Snapshot) -> Coded:
    reads = CodeReads(partial(_coded, transaction), partial(_added, transaction))
    file = snapshot.file
    if file is None or identity_of_store(one.store) != file:
        return reads.every()
    at = CodesAt(one.store, one.id, file, snapshot.state, snapshot.ticket)
    return codes(at, reads)


def embedded_by(
    model: str, one: Collection, transaction: Reading, codes: CodeSource, snapshot: Snapshot
) -> Vectors | None:
    found = model_of(transaction)
    if found is None:
        return None
    if found != model:
        said = f"its vectors are of {found}, not of {model}"
        raise StoreUnavailableError(said, EMBED_REMEDY.format(model=model), code=Problem.OTHER_MODEL)
    refuse_recipe(transaction, model)
    return Vectors(_codes_of(one, transaction, codes, snapshot))


def _vectors(model: str, one: Collection, transaction: Reading, wants: Wants, snapshot: Snapshot) -> Vectors:
    try:
        found = embedded_by(model, one, transaction, wants.codes, snapshot)
    except StoreUnavailableError as error:
        if wants.vectors_required or error.code is not Problem.OTHER_MODEL:
            raise
        return replace(no_vectors(), unlike=error)
    if found is not None:
        return replace(found, unembedded=left(transaction))
    if wants.vectors_required and left(transaction):
        raise StoreUnavailableError("it holds no vectors yet", UNEMBEDDED_REMEDY, code=Problem.NOT_EMBEDDED)
    return replace(no_vectors(), unembedded=left(transaction))


def _keywords(one: Collection, transaction: Reading, allowed: Passing | None, decoded: DecodedSource) -> Keywords:
    refuse_stale(transaction)
    at = KeywordsAt(one.store, one.id, keyword_generation(transaction))
    return Keywords(lists.opened(transaction, decoded(at)), allowed)


def _held(
    one: Collection, transaction: Reading, allowed: Passing | None, wants: Wants, snapshot: Snapshot
) -> tuple[Keywords | None, Vectors | None]:
    keywords = _keywords(one, transaction, allowed, wants.decoded) if wants.keywords else None
    if wants.model is None:
        return keywords, None
    return keywords, replace(_vectors(wants.model, one, transaction, wants, snapshot), allowed=allowed)


def keywords_alone(collection: str, error: StoreUnavailableError) -> Notice:
    return Notice(error.code, f"{error.message}: searched by keyword alone", error.remedy, collection)


def _unembedded(collection: Collection, count: int) -> Notice:
    holds, passed = ("holds", "it") if count == 1 else ("hold", "them")
    said = f"{count:,} of its passages {holds} no vector yet: a search by meaning passes {passed} over"
    return Notice(Problem.NOT_EMBEDDED, said, UNEMBEDDED_REMEDY, collection.name)


def _notes(collection: Collection, vectors: Vectors) -> list[Notice]:
    if vectors.unlike is not None:
        return [keywords_alone(collection.name, vectors.unlike)]
    return [_unembedded(collection, vectors.unembedded)] if vectors.unembedded else []


def _out_of_time(held: Open, one: Collection, wants: Wants, expired: Expired) -> bool:
    if wants.model is None or not held.searching or not expired():
        return False
    held.left_out.append(Notice(Problem.OUT_OF_TIME, OUT_OF_TIME, OUT_OF_TIME_REMEDY, one.name))
    held.cut = True
    return True


def _searching(one: Collection, asked: Narrowing, wants: Wants) -> Searching | RuledOut:
    resources = ExitStack()
    with unavailable_if_unusable(one.store):
        try:
            ahead = resources.enter_context(closing(Ahead(one.store, allowance=wants.readers_ahead)))
            file = identity_of_store(one.store)
            connection = resources.enter_context(read_connected(one.store, one.id))
            transaction = resources.enter_context(reading(connection, ahead))
            snapshot = snapshot_of(one, file, transaction, wants.codes)
            found = condition_in(asked, one, transaction)
            ruled = ruled_out(one.name, transaction, found)
            if ruled is not None:
                resources.close()
                return ruled
            allowed = None if found is None else Passing(transaction, found)
            return Searching(one, transaction, *_held(one, transaction, allowed, wants, snapshot), resources)
        except BaseException:
            resources.close()
            raise


def opened(cleanup: ExitStack, asked: Narrowing, wants: Wants, expired: Expired = never) -> Open:
    held = Open(ruled_out=asked.ruled_out, expired=expired)
    for one in asked.collections:
        if _out_of_time(held, one, wants, expired):
            continue
        try:
            each = _searching(one, asked, wants)
        except StoreUnavailableError as error:
            held.said(one, error)
            continue
        if isinstance(each, RuledOut):
            held.ruled_out += 1
            held.left_out += each.notices
            continue
        cleanup.callback(each.resources.close)
        held.searching.append(each)
        if each.vectors is not None:
            held.left_out += _notes(one, each.vectors)
    return held
