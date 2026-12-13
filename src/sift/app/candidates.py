from contextlib import ExitStack
from dataclasses import replace
from functools import partial
from pathlib import Path

from sift.api.collections import Audience
from sift.api.errors import Problem
from sift.api.notices import Notice
from sift.api.search import Hit, SearchHybrid, SearchKeywords, SearchResult, SearchVectors
from sift.api.sharing import CandidatesFound, FindCandidates, SharedCandidate
from sift.app import query, searching
from sift.app.collections import searchable
from sift.app.hits import Retrieved
from sift.app.search import search
from sift.app.searching import Watching, despite_losses
from sift.app.vector_candidates import RESCORING, alike_or_by_keywords, query_vector
from sift.app.vsearch import vsearch
from sift.inference.models import Models

EVERY_FIELD = ("*",)
NOTHING_MISSED = frozenset({Problem.FIELD_NOT_HELD})


def _asked[R: (SearchKeywords, SearchVectors, SearchHybrid)](kind: type[R], request: FindCandidates) -> R:
    return kind(
        request.query,
        k=request.k,
        collections=request.collections,
        path=request.path,
        filters=request.filters,
        fields=EVERY_FIELD,
        links_to=request.links_to,
        linked_from=request.linked_from,
        all_passages=request.all_passages,
        budget=request.budget,
    )


def _candidate(hit: Hit, cosine: float | None = None) -> SharedCandidate:
    fields = dict(hit.fields or {})
    return SharedCandidate(
        hit.id, hit.collection, hit.path, hit.title, hit.first_line, hit.last_line, hit.score, hit.text, fields, cosine
    )


def _missing(*notices: Notice) -> tuple[Notice, ...]:
    return tuple(each for each in notices if each.code not in NOTHING_MISSED)


def _ranked(result: SearchResult, model: str | None = None) -> CandidatesFound:
    found = tuple(_candidate(hit) for hit in result.hits)
    left_out = _missing(*result.unsearched, *result.left_out)
    return CandidatesFound(found, model, result.searched, result.partial, len(found), left_out, result.ruled_out)


def _gathered(one: Retrieved, cosines: dict[int, float]) -> SharedCandidate:
    return _candidate(replace(one.hit, fields=one.fields), cosines.get(one.chunk))


def _hybrid(home: Path, request: FindCandidates, models: Models, watching: Watching) -> CandidatesFound:
    asked = replace(_asked(SearchHybrid, request), candidates=request.candidates)
    expired = searching.expired_after(request.budget, watching.clock)
    narrowing = searching.narrowed(home, asked, watching.audience)
    with ExitStack() as cleanup:
        stores = searching.opened(cleanup, narrowing, watching.wants(keywords=True, model=models.name), expired)
        embedded = any(map(query.embedded, stores.searching))
        vector = query_vector(models, request.query) if embedded else None
        if vector is not None:
            alike_or_by_keywords(stores, models.name, vector)
        hybrid = query.HybridAsked(asked, models, RESCORING, expired, query.any_word(request.query))
        got = despite_losses(partial(query.gathered, stores, vector, hybrid, request.candidates))
        despite_losses(stores.closed)
        found = tuple(_gathered(each, got.cosines) for each in got.candidates)
        left_out = _missing(*stores.unsearched, *stores.left_out)
        model = models.name if embedded else None
        cut = got.cut or stores.cut
        return CandidatesFound(found, model, len(stores.searching), cut, got.deepest, left_out, stores.ruled_out)


def _scoped(home: Path, request: FindCandidates, audience: Audience) -> FindCandidates | None:
    if request.collections or not request.left_out:
        return request
    left = {name.casefold() for name in request.left_out}
    kept = tuple(one.name for one in searchable(home, (), audience) if one.name.casefold() not in left)
    return replace(request, collections=kept, left_out=()) if kept else None


def candidates(home: Path, asked: FindCandidates, models: Models, watching: Watching) -> CandidatesFound:
    request = _scoped(home, asked, watching.audience)
    if request is None:
        return CandidatesFound((), None, 0)
    if request.mode == "keyword":
        return _ranked(search(home, _asked(SearchKeywords, request), watching))
    if request.mode == "semantic":
        return _ranked(vsearch(home, _asked(SearchVectors, request), models, watching=watching), models.name)
    return _hybrid(home, request, models, watching)
