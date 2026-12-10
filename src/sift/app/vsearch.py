from contextlib import ExitStack
from functools import partial
from pathlib import Path

from sift.api.search import SearchResult, SearchVectors
from sift.app import hits, searching
from sift.app.elsewhere import elsewhere, narrowed, scope_of
from sift.app.loading import prepared
from sift.app.searching import WATCHING, Ranked, Watching, despite_losses
from sift.app.vector_candidates import RESCORING, Rescoring, alike, cosines, nearest_hits, query_vector
from sift.inference.models import Models

EMPTY_REMEDY = "say what to find, e.g. how dark matter halos form"


def vsearch(
    home: Path,
    request: SearchVectors,
    models: Models,
    asked: Rescoring = RESCORING,
    watching: Watching = WATCHING,
) -> SearchResult:
    searching.checked(request)
    searching.checked_query(request.query, EMPTY_REMEDY)
    expired = searching.expired_after(request.budget, watching.clock)
    others = elsewhere(home, request, "semantic", watching, models.name)
    narrowing = narrowed(home, request, watching.audience, others=others is not None)
    with ExitStack() as cleanup:
        stores = searching.opened(cleanup, narrowing, watching.wants(model=models.name, vectors_required=True), expired)
        local = any(vectors.coded.codes.rows for _, vectors in stores.embedded())
        if not local and others is None:
            return hits.result(stores, hits.Answered(()), "vectors")
        prepared(watching.report, (models.prepare,))
        query = query_vector(models, request.query)
        if others is not None:
            others.rescored = partial(cosines, models, query)
        scope = scope_of(narrowing, others)
        if not local:
            answered = despite_losses(partial(hits.answered, stores, _none, request, scope.also))
            return hits.result(stores, answered, "vectors", scope.reached())
        alike(stores, models.name, query)
        return hits.result(stores, nearest_hits(stores, request, query, asked, scope.also), "vectors", scope.reached())


def _none(_wanted: int) -> Ranked:
    return Ranked(())
