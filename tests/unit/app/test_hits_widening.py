from contextlib import ExitStack
from pathlib import Path

import pytest

from sift.api.search import MOST_HITS, SearchKeywords
from sift.app import hits, searching
from sift.app.elsewhere import narrowed
from sift.app.keyword_candidates import Wanted, found
from sift.app.searching import WATCHING, Ranked
from sift.domain.query.grammar import parsed
from sift.retrieval.keyword.search import TUNING
from tests.homes import home_of

PASSAGES_BEYOND_THE_MOST = 4 * MOST_HITS


@pytest.mark.parametrize("k", [1, MOST_HITS - 1, MOST_HITS])
def test_a_search_whose_passages_all_belong_to_one_document_widens_no_further_than_the_most_hits_and_is_partial(
    tmp_path: Path, k: int
) -> None:
    home = home_of(tmp_path, {"notes/one.md": "---\ndoi: 10.1000/pigment\n---\n# One\n\nPigment and binder.\n"})
    request = SearchKeywords("pigment", k=k)
    asked: list[int] = []
    with ExitStack() as cleanup:
        stores = searching.opened(
            cleanup, narrowed(home, request, WATCHING.audience, others=False), WATCHING.wants(keywords=True)
        )
        (passage,) = found(
            stores, Wanted(1, by_document=False, tuning=TUNING, expired=lambda: False), parsed("pigment")
        ).found

        def rank(wanted: int) -> Ranked:
            asked.append(wanted)
            return Ranked([passage] * min(wanted, PASSAGES_BEYOND_THE_MOST))

        answered = hits.answered(stores, rank, request)
    assert (asked[-1], max(asked)) == (MOST_HITS + 1, MOST_HITS + 1)
    assert ([hit.id for _, hit in answered.found], answered.cut, answered.filled) == (["notes/one.md"], True, k == 1)
