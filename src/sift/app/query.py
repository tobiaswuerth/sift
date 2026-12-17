from collections.abc import Mapping, Sequence
from contextlib import ExitStack
from dataclasses import dataclass, replace
from functools import partial
from pathlib import Path

import numpy as np

from sift.api.errors import ModelUnavailableError, Problem
from sift.api.events import Reporter
from sift.api.fields import FieldValue
from sift.api.ids import ChunkId, owner
from sift.api.notices import Notice
from sift.api.search import SearchHybrid, SearchResult
from sift.app import hits, searching
from sift.app.elsewhere import Elsewhere, elsewhere, narrowed, scope_of
from sift.app.hits import Retrieved, read
from sift.app.keyword_candidates import Wanted, found
from sift.app.loading import prepared
from sift.app.searching import WATCHING, Open, Searching, Watching, despite_losses
from sift.app.vector_candidates import (
    QUERY_REMEDY,
    RESCORING,
    Nearest,
    Rescoring,
    alike_or_by_keywords,
    cosines,
    near,
    query_vector,
)
from sift.domain.arrays import floats, ints
from sift.domain.codec.codes import Floats
from sift.domain.query.expressions import NOTHING, Expression
from sift.domain.query.grammar import MOST_WORDS, any_phrase
from sift.domain.rank.best import Best
from sift.domain.rank.hybrid import blend, named, passage, words
from sift.inference.models import Models
from sift.retrieval.keyword.leaves import Expired, never
from sift.retrieval.keyword.search import TUNING

EMPTY_REMEDY = "ask a question, e.g. how dark matter halos form"
RERANK_PART = 32
WORDS_REMEDY = "ask in fewer words to search by every one of them"


@dataclass(frozen=True, slots=True)
class Gathered:
    candidates: list[Retrieved]
    cosines: dict[int, float]
    deepest: int
    cut: bool


@dataclass(frozen=True, slots=True)
class QuestionWords:
    expression: Expression
    words: int


def any_word(text: str) -> QuestionWords:
    found_words = list(dict.fromkeys(words(text)))
    kept = found_words[:MOST_WORDS]
    return QuestionWords(any_phrase(kept) if kept else NOTHING, len(found_words))


def _cut_words(keywords: QuestionWords) -> list[Notice]:
    if keywords.words <= MOST_WORDS:
        return []
    said = f"the question holds {keywords.words:,} words: its keywords are the first {MOST_WORDS:,}"
    return [Notice(Problem.TOO_MANY_WORDS, said, WORDS_REMEDY)]


@dataclass(frozen=True, slots=True)
class HybridAsked:
    request: SearchHybrid
    models: Models
    rescoring: Rescoring
    expired: Expired
    keywords: QuestionWords


@dataclass(frozen=True, slots=True)
class CandidateChunks:
    chunks: list[int]
    deepest: int
    cut: bool


def _candidates(stores: Open, asked: HybridAsked, query: Floats | None, wanted: int) -> CandidateChunks:
    by_document = not asked.request.all_passages
    keyword = found(stores, Wanted(wanted, by_document, TUNING, asked.expired), asked.keywords.expression)
    semantic = near(stores, Best(wanted, by_document), query, asked.rescoring) if query is not None else Nearest(())
    chunks = list(dict.fromkeys([each.chunk for each in keyword.found] + [each.chunk for each in semantic.found]))
    return CandidateChunks(chunks, max(len(keyword.found), len(semantic.found)), keyword.cut or semantic.cut)


def _cosines(one: Searching, chunks: Sequence[int], query: Floats, asked: Rescoring) -> dict[int, float]:
    ids, rows = asked.read(one.transaction, np.array(chunks, np.int64))
    scores = rows.astype(np.float32) @ query if len(ids) else np.zeros(0, np.float32)
    return dict(zip(ints(ids), floats(scores), strict=True))


def embedded(one: Searching) -> bool:
    return one.vectors is not None and bool(one.vectors.coded.codes.rows)


def gathered(stores: Open, query: Floats | None, asked: HybridAsked, wanted: int) -> Gathered:
    found_now = _candidates(stores, asked, query, wanted)
    candidates: list[Retrieved] = []
    cosines: dict[int, float] = {}
    for one in list(stores.searching):
        mine = [chunk for chunk in found_now.chunks if owner(chunk) == one.collection.id]
        if not mine:
            continue
        candidates += stores.guarded(one, partial(read, one, mine, dict.fromkeys(mine, 0.0), whole=True))
        if query is not None and embedded(one):
            cosines |= stores.guarded(one, partial(_cosines, one, mine, query, asked.rescoring))
    return Gathered(candidates, cosines, found_now.deepest, found_now.cut)


def _values(value: FieldValue) -> list[str]:
    texts: list[str] = []
    todo = [value]
    while todo:
        item = todo.pop()
        if isinstance(item, list):
            todo.extend(reversed(item))
        elif item is not None and not isinstance(item, dict):
            texts.append(str(item))
    return texts


@dataclass(eq=False, frozen=True, slots=True)
class Reranked:
    candidates: list[Retrieved]
    scores: Floats
    cut: bool


def _reranked(asked: HybridAsked, shown: Mapping[ChunkId, str], kept: dict[ChunkId, float]) -> bool:
    new = [chunk for chunk in shown if chunk not in kept]
    step = max(1, len(new)) if asked.expired is never else RERANK_PART
    for start in range(0, len(new), step):
        if start and asked.expired():
            return True
        part = new[start : start + step]
        found = asked.models.rerank(asked.request.query, [shown[chunk] for chunk in part]).astype(np.float64)
        if not bool(np.isfinite(found).all()):
            raise ModelUnavailableError("the reranker gave no score for some passages", QUERY_REMEDY)
        kept.update(zip(part, floats(found), strict=True))
    return False


def _scored(asked: HybridAsked, gathered: Gathered, kept: dict[ChunkId, float]) -> Reranked:
    question = frozenset(words(asked.request.query))
    names = {
        each.chunk: named(
            [text for key, value in each.fields.items() if key != "title" for text in _values(value)], question
        )
        for each in gathered.candidates
    }
    shown = {
        each.chunk: passage(each.hit.title, names[each.chunk], each.hit.text or "") for each in gathered.candidates
    }
    cut = _reranked(asked, shown, kept)
    candidates = [each for each in gathered.candidates if each.chunk in kept]
    rerank = np.array([kept[each.chunk] for each in candidates], np.float64)
    cosine = np.array([gathered.cosines.get(each.chunk, np.nan) for each in candidates], np.float64)
    named_ones = np.array([bool(names[each.chunk]) for each in candidates], np.bool_)
    return Reranked(candidates, blend(rerank, cosine, named_ones).astype(np.float32), cut)


def _first_of_each(ranked: list[Retrieved]) -> list[Retrieved]:
    seen: set[str] = set()
    kept: list[Retrieved] = []
    for each in ranked:
        if each.hit.id not in seen:
            seen.add(each.hit.id)
            kept.append(each)
    return kept


def _ordered(request: SearchHybrid, candidates: list[Retrieved], scores: Floats) -> list[Retrieved]:
    order = ints(np.lexsort((np.array([each.chunk for each in candidates], np.int64), -scores)))
    held = floats(scores)
    ranked = [replace(candidates[at], hit=replace(candidates[at].hit, score=held[at])) for at in order]
    return ranked if request.all_passages else hits.one_each(_first_of_each(ranked))


@dataclass(frozen=True, slots=True)
class Pool:
    ranked: list[Retrieved]
    cut: bool
    deepest: int = 0


def _with_others(here: Gathered, others: Elsewhere | None, wanted: int) -> Gathered:
    if others is None:
        return here
    there = others.found(wanted)
    candidates, cosines = [*here.candidates, *there.retrieved], {**here.cosines, **there.cosines}
    return Gathered(candidates, cosines, max(here.deepest, there.deepest), here.cut or there.cut)


def _ranked(stores: Open, asked: HybridAsked, query: Floats | None, others: Elsewhere | None) -> Pool:
    request = asked.request
    wanted, kept = max(request.candidates, request.wanted + 1), dict[ChunkId, float]()
    while True:
        found = _with_others(despite_losses(partial(gathered, stores, query, asked, wanted)), others, wanted)
        if not found.candidates:
            return Pool([], found.cut)
        scored = _scored(asked, found, kept)
        ranked = _ordered(request, scored.candidates, scored.scores)
        cut = found.cut or scored.cut
        if cut or len(ranked) > request.wanted or found.deepest < wanted:
            return Pool(ranked, cut, found.deepest)
        if hits.at_widest(wanted) or asked.expired():
            return Pool(ranked, cut=True, deepest=found.deepest)
        wanted = hits.widened(wanted)


def _anew(request: SearchHybrid, pool: Pool) -> bool:
    return request.offset > 0 and pool.deepest > request.candidates and len(pool.ranked) > request.offset


def _answered(stores: Open, asked: HybridAsked, report: Reporter, others: Elsewhere | None) -> hits.Answered:
    request, models = asked.request, asked.models
    if not stores.searching and others is None:
        return hits.Answered(())
    vectors = any(map(embedded, stores.searching)) or others is not None
    prepared(report, (models.prepare, models.prepare_ranker) if vectors else (models.prepare_ranker,))
    query = query_vector(models, request.query) if vectors else None
    if query is not None:
        alike_or_by_keywords(stores, models.name, query)
    if query is not None and others is not None:
        others.rescored = partial(cosines, models, query)
    pool = _ranked(stores, asked, query, others)
    ranked = pool.ranked
    plain = [replace(each, hit=replace(each.hit, text=None)) for each in ranked] if request.compact else ranked
    return replace(hits.shown_of(plain, request, cut=pool.cut), ranked_anew=_anew(request, pool))


def _checked(request: SearchHybrid) -> None:
    searching.checked(request)
    searching.checked_query(request.query, EMPTY_REMEDY)


def query(
    home: Path,
    request: SearchHybrid,
    models: Models,
    asked: Rescoring = RESCORING,
    watching: Watching = WATCHING,
) -> SearchResult:
    _checked(request)
    expired = searching.expired_after(request.budget, watching.clock)
    others = elsewhere(home, request, "hybrid", watching, models.name)
    narrowing = narrowed(home, request, watching.audience, others=others is not None)
    with ExitStack() as cleanup:
        stores = searching.opened(
            cleanup,
            narrowing,
            watching.wants(keywords=True, model=models.name),
            expired,
        )
        keywords = any_word(request.query)
        stores.left_out.extend(_cut_words(keywords))
        answered = _answered(stores, HybridAsked(request, models, asked, expired, keywords), watching.report, others)
        return hits.result(stores, answered, "reranker", scope_of(narrowing, others).reached())
