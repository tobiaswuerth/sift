from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field, replace
from functools import partial
from pathlib import Path
from types import MappingProxyType

from sift.api.collections import Audience
from sift.api.errors import InvalidRequestError, NotFoundError, Problem, SiftError
from sift.api.ids import MOST_COLLECTIONS, ChunkId, CollectionId, first_row
from sift.api.notices import Notice, notice_of
from sift.api.search import MOST_HITS, Hit, Options, SearchHybrid, SearchKeywords, SearchVectors
from sift.api.serving import machine_address
from sift.api.sharing import (
    CONNECTED_ADDRESS,
    CandidateMode,
    CandidatesFound,
    FindCandidates,
    NamedMachine,
    SharedCandidate,
)
from sift.app.collections import searchable
from sift.app.hits import Also, Reached, Retrieved, Scope
from sift.app.linked import Narrowing, narrowing
from sift.app.searching import Watching
from sift.app.sharing import Machines
from sift.app.together import each_at_once
from sift.storage.connections import SEEING_MACHINES, SEPARATOR, MachineConnection, connected, connections

INACTIVE_REMEDY = "activate it"
ELSEWHERE = CollectionId(MOST_COLLECTIONS)


@dataclass(frozen=True, slots=True)
class MachineTarget:
    connection: MachineConnection
    named: tuple[str, ...]


@dataclass(frozen=True, slots=True)
class Fetched:
    retrieved: tuple[Retrieved, ...] = ()
    cosines: Mapping[int, float] = MappingProxyType({})
    deepest: int = 0
    cut: bool = False


def split(names: Sequence[str]) -> tuple[tuple[str, ...], tuple[str, ...]]:
    return tuple(one for one in names if SEPARATOR not in one), tuple(one for one in names if SEPARATOR in one)


def targets(home: Path, names: Sequence[str], audience: Audience) -> tuple[MachineTarget, ...]:
    if audience not in SEEING_MACHINES:
        return ()
    known = connections(home)
    if not names:
        return tuple(MachineTarget(one, ()) for one in known)
    grouped: dict[str, list[str]] = {}
    for name in split(names)[1]:
        machine, _, collection = name.partition(SEPARATOR)
        one = connected(known, machine)
        if collection.casefold() in one.inactive:
            said = f"the collection {one.name}{SEPARATOR}{collection!r} is inactive"
            raise InvalidRequestError(said, INACTIVE_REMEDY, code=Problem.INACTIVE_COLLECTION)
        grouped.setdefault(one.name, []).append(collection)
    return tuple(MachineTarget(connected(known, machine), tuple(named)) for machine, named in grouped.items())


def narrowed(home: Path, request: Options, audience: Audience, *, others: bool) -> Narrowing:
    local, _ = split(request.collections)
    if request.collections and not local:
        return narrowing(home, _elsewhere_alone(request), (), audience)
    try:
        scope = searchable(home, local, audience)
    except InvalidRequestError:
        if local or not others:
            raise
        return narrowing(home, _elsewhere_alone(request), (), audience)
    try:
        return narrowing(home, request, scope, audience)
    except NotFoundError as error:
        if not others or error.code is not Problem.UNKNOWN_NOTE:
            raise
        return replace(narrowing(home, _elsewhere_alone(request), (), audience), ruled_out=len(scope))


def _elsewhere_alone(request: Options) -> Options:
    return replace(request, links_to=(), linked_from=())


def _left_out(target: MachineTarget) -> tuple[str, ...]:
    return tuple(sorted(target.connection.inactive))


@dataclass(slots=True, eq=False)
class Elsewhere:
    machines: Machines
    audience: Audience
    asked: FindCandidates
    model: str | None
    targets: tuple[MachineTarget, ...]
    chunks: dict[tuple[str, str, int, int], ChunkId] = field(default_factory=dict[tuple[str, str, int, int], ChunkId])
    away: dict[str, Notice] = field(default_factory=dict[str, Notice])
    searched: dict[str, int] = field(default_factory=dict[str, int])
    ruled_out: dict[str, int] = field(default_factory=dict[str, int])
    latest: Fetched = field(default_factory=Fetched)
    rescored: Callable[[Sequence[str]], Sequence[float]] | None = None
    bare: bool = False

    def _chunk(self, machine: str, one: SharedCandidate) -> ChunkId:
        key = (machine, one.id, one.first_line, one.last_line)
        return self.chunks.setdefault(key, ChunkId(first_row(ELSEWHERE) + len(self.chunks)))

    def _retrieved(self, machine: str, one: SharedCandidate) -> Retrieved:
        named = f"{machine}{SEPARATOR}{one.collection}"
        hit = Hit(
            f"{machine}{SEPARATOR}{one.id}",
            named,
            one.path,
            one.title,
            one.first_line,
            one.last_line,
            one.score,
            None if self.bare else one.text,
        )
        return Retrieved(self._chunk(machine, one), hit, one.fields)

    def _reply(self, wanted: int, target: MachineTarget) -> CandidatesFound | SiftError:
        connection = target.connection
        machine = NamedMachine(connection.name, machine_address(connection.address, CONNECTED_ADDRESS))
        most = min(wanted, MOST_HITS)
        try:
            asked = replace(self.asked, collections=target.named, k=most, candidates=most, left_out=_left_out(target))
            return self.machines.candidates(machine, asked, self.audience)
        except SiftError as error:
            return error

    def _taken(self, target: MachineTarget, got: CandidatesFound | SiftError) -> Fetched:
        name = target.connection.name
        if isinstance(got, SiftError):
            self.away[name] = notice_of(got, name)
            return Fetched()
        self.searched[name] = got.searched
        self.ruled_out[name] = got.ruled_out
        for each in got.left_out:
            named = f"{name}{SEPARATOR}{each.collection}" if each.collection else name
            self.away[named] = replace(each, collection=named)
        kept = list(got.found)
        if got.model is None or got.model != self.model:
            kept = self._scored_here(kept)
        retrieved = tuple(self._retrieved(name, one) for one in kept)
        pairs = zip(retrieved, kept, strict=True)
        cosines: dict[int, float] = {each.chunk: one.cosine for each, one in pairs if one.cosine is not None}
        return Fetched(retrieved, cosines, got.deepest, got.cut)

    def _scored_here(self, found: list[SharedCandidate]) -> list[SharedCandidate]:
        if self.rescored is None or not found:
            return [replace(one, cosine=None) for one in found]
        scores = self.rescored([one.text or one.title for one in found])
        return [replace(one, score=score, cosine=score) for one, score in zip(found, scores, strict=True)]

    def found(self, wanted: int) -> Fetched:
        asking = [target for target in self.targets if target.connection.name not in self.away]
        replies = each_at_once(partial(self._reply, wanted), asking)
        each = [self._taken(target, got) for target, got in zip(asking, replies, strict=True)]
        self.latest = Fetched(
            tuple(one for got in each for one in got.retrieved),
            {chunk: cosine for got in each for chunk, cosine in got.cosines.items()},
            max((got.deepest for got in each), default=0),
            any(got.cut for got in each),
        )
        return self.latest

    def reached(self) -> Reached:
        searched, ruled_out = sum(self.searched.values()), sum(self.ruled_out.values())
        return Reached(frozenset({ELSEWHERE}), searched, tuple(self.away.values()), self.latest.cut, ruled_out)


type SearchAsked = SearchKeywords | SearchVectors | SearchHybrid


def elsewhere(
    home: Path, request: SearchAsked, mode: CandidateMode, watching: Watching, model: str | None
) -> Elsewhere | None:
    if watching.machines is None:
        return None
    reaching = targets(home, request.collections, watching.audience)
    if not reaching:
        return None
    asked = FindCandidates(
        request.query,
        mode=mode,
        path=request.path,
        filters=request.filters,
        links_to=request.links_to,
        linked_from=request.linked_from,
        all_passages=request.all_passages,
        budget=request.budget,
    )
    bare = request.compact and mode != "hybrid"
    return Elsewhere(watching.machines, watching.audience, asked, model, reaching, bare=bare)


def _retrieved_by(others: Elsewhere) -> Callable[[int], Sequence[Retrieved]]:
    def found(wanted: int) -> Sequence[Retrieved]:
        return others.found(wanted).retrieved

    return found


def scope_of(narrowing: Narrowing, others: Elsewhere | None) -> Scope:
    if others is None:
        return Scope(narrowing)
    return Scope(narrowing, Also(elsewhere=_retrieved_by(others)), others.reached)
