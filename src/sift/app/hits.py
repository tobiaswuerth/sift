from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, replace
from functools import partial

from sift.api.errors import Problem
from sift.api.fields import Fields
from sift.api.ids import ChunkId, CollectionId, owner
from sift.api.notices import Notice
from sift.api.search import MOST_HITS, Hit, Options, ScoredBy, SearchResult
from sift.app.linked import Narrowing
from sift.app.searching import Open, Ranked, ScoredChunk, Searching, despite_losses
from sift.domain.errors import DamagedError
from sift.domain.query import fields as shown
from sift.domain.rank.hybrid import standing_out
from sift.domain.rank.works import one_per_work, work_of_fields
from sift.domain.text.kinds import public_id
from sift.storage.documents import fields_by_document, passages
from sift.storage.texts import TextSpan, spans_text

WIDER = 2
UNHELD_REMEDY = "name a front matter field the results hold, e.g. title"


@dataclass(frozen=True, slots=True)
class Answered:
    found: Sequence[tuple[int, Hit]]
    cut: bool = False
    more: bool = False
    loosened: bool = False
    unheld: tuple[Notice, ...] = ()
    ranked_anew: bool = False
    filled: bool = False


@dataclass(frozen=True, slots=True)
class Retrieved:
    chunk: ChunkId
    hit: Hit
    fields: Fields


def read(one: Searching, chunks: Sequence[int], scores: Mapping[int, float], *, whole: bool) -> list[Retrieved]:
    held = passages(one.transaction, [ChunkId(chunk) for chunk in chunks])
    if len(held) < len(set(chunks)):
        raise DamagedError("a passage the search found is missing from the store")
    documents = sorted({passage.document for passage in held.values()})
    spans = [TextSpan(passage.document, passage.start, passage.length) for passage in held.values()]
    text: list[str | None] = [*spans_text(one.transaction, spans)] if whole else [None] * len(spans)
    fields = fields_by_document(one.transaction, documents)
    return [
        Retrieved(
            chunk,
            Hit(
                public_id(one.collection.name, passage.path, passage.key),
                one.collection.name,
                passage.path,
                passage.title,
                passage.first_line,
                passage.last_line,
                scores[chunk],
                cut,
            ),
            fields.get(passage.document, {}),
        )
        for (chunk, passage), cut in zip(held.items(), text, strict=True)
    ]


def _work(each: Retrieved) -> str | None:
    return work_of_fields(each.fields)


def _copied(best: Retrieved, copy: Retrieved) -> Retrieved:
    return replace(best, hit=replace(best.hit, also=(*best.hit.also, copy.hit.id)))


def one_each(reads: Sequence[Retrieved]) -> list[Retrieved]:
    return one_per_work(reads, _work, _copied)


def hits(stores: Open, found: Sequence[ScoredChunk], request: Options, copy_of: str | None = None) -> list[Retrieved]:
    scores = {each.chunk: each.score for each in found}
    by_chunk: dict[int, Retrieved] = {}
    for one in list(stores.searching):
        mine = [each.chunk for each in found if owner(each.chunk) == one.collection.id]
        reads = stores.guarded(one, partial(read, one, mine, scores, whole=not request.compact)) if mine else []
        by_chunk |= {each.chunk: each for each in reads}
    seen = [by_chunk[each.chunk] for each in found if copy_of is None or _work(by_chunk[each.chunk]) != copy_of]
    return seen if request.all_passages else one_each(seen)


def presented(ranked: Sequence[Retrieved], request: Options) -> list[tuple[int, Hit]]:
    reads = ranked[: standing_out([each.hit.score for each in ranked])] if request.adaptive else ranked
    every = range(len(reads)) if request.sort is None else shown.order([each.fields for each in reads], request.sort)
    order = every[request.offset :]
    wanted = request.fields
    return [
        (reads[at].chunk, replace(reads[at].hit, fields=shown.picked(reads[at].fields, wanted) if wanted else None))
        for at in order
    ]


def always() -> bool:
    return True


def nothing_elsewhere(_wanted: int) -> Sequence[Retrieved]:
    return ()


@dataclass(frozen=True, slots=True)
class Also:
    more: Callable[[], bool] = always
    elsewhere: Callable[[int], Sequence[Retrieved]] = nothing_elsewhere
    copy_of: str | None = None


ALSO = Also()


@dataclass(frozen=True, slots=True)
class Reached:
    live: frozenset[CollectionId] = frozenset()
    searched: int = 0
    unsearched: tuple[Notice, ...] = ()
    cut: bool = False
    ruled_out: int = 0


NOT_REACHED = Reached()


def merged(here: Sequence[Retrieved], there: Sequence[Retrieved]) -> list[Retrieved]:
    return sorted([*here, *there], key=lambda each: -each.hit.score) if there else list(here)


def _unheld(kept: Sequence[Retrieved], request: Options) -> tuple[Notice, ...]:
    if not kept:
        return ()
    each = [read.fields for read in kept]
    sort = shown.unsorted(each, request.sort)
    by = f"no result holds {sort!r}, the field to sort by: the results stand as ranked"
    sorting = [Notice(Problem.FIELD_NOT_HELD, by, shown.SORT_REMEDY)] if sort is not None else []
    named = [f"no result holds the field {name!r}" for name in shown.unheld(each, request.fields)]
    return (*sorting, *(Notice(Problem.FIELD_NOT_HELD, said, UNHELD_REMEDY) for said in named))


def shown_of(ranked: Sequence[Retrieved], request: Options, *, cut: bool, loosened: bool = False) -> Answered:
    kept = ranked[: request.wanted]
    found = presented(kept, request)
    more = len(ranked) > request.offset + len(found)
    return Answered(found, cut, more, loosened, _unheld(kept, request), filled=len(ranked) >= request.wanted)


def widened(wanted: int) -> int:
    return min(wanted * WIDER, MOST_HITS + 1)


def at_widest(wanted: int) -> bool:
    return wanted > MOST_HITS


def answered(
    stores: Open,
    rank: Callable[[int], Ranked],
    request: Options,
    also: Also = ALSO,
) -> Answered:
    wanted = request.wanted + 1
    while True:
        found = rank(wanted)
        held = merged(hits(stores, found.found, request, also.copy_of), also.elsewhere(wanted))
        if len(held) > request.wanted or len(found.found) < wanted or found.cut:
            return shown_of(held, request, cut=found.cut, loosened=found.loosened)
        if at_widest(wanted) or not also.more():
            return shown_of(held, request, cut=True, loosened=found.loosened)
        wanted = widened(wanted)


def result(stores: Open, answered: Answered, scored_by: ScoredBy, reached: Reached = NOT_REACHED) -> SearchResult:
    despite_losses(stores.closed)
    live = {one.collection.id for one in stores.searching} | reached.live
    found = tuple(hit for chunk, hit in answered.found if owner(chunk) in live)
    searched, unsearched = len(stores.searching) + reached.searched, (*stores.unsearched, *reached.unsearched)
    left_out = (*stores.left_out, *answered.unheld)
    partial = answered.cut or stores.cut or reached.cut
    return SearchResult(
        found,
        searched,
        unsearched,
        partial=partial,
        ruled_out=stores.ruled_out + reached.ruled_out,
        left_out=left_out,
        more=answered.more or (partial and answered.filled),
        loosened=answered.loosened,
        ranked_anew=answered.ranked_anew,
        scored_by=scored_by,
    )


def also_unsearched(found: SearchResult, more: Sequence[Notice]) -> SearchResult:
    said = {each.collection for each in found.unsearched}
    return replace(found, unsearched=(*found.unsearched, *(each for each in more if each.collection not in said)))


def not_reached() -> Reached:
    return NOT_REACHED


@dataclass(frozen=True, slots=True)
class Scope:
    narrowing: Narrowing
    also: Also = ALSO
    reached: Callable[[], Reached] = not_reached
