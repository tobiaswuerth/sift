from pathlib import Path

import pytest

from sift.api.search import SearchHybrid
from sift.app.query import query
from sift.app.searching import Watching
from tests.homes import home_of
from tests.hybrid_notes import COPIES, noted
from tests.models import Hashed


def anew(home: Path, asked: SearchHybrid) -> bool:
    return query(home, asked, Hashed()).ranked_anew


@pytest.mark.parametrize(
    "asked",
    [
        SearchHybrid("note", k=2, offset=2, candidates=2),
        SearchHybrid("note", k=1, offset=1, candidates=1),
        SearchHybrid("note", k=10, offset=2, candidates=2),
    ],
)
def test_a_page_past_the_candidates_is_said_to_be_ranked_anew_from_the_first_result_past_them_to_the_last(
    tmp_path: Path, asked: SearchHybrid
) -> None:
    assert anew(noted(tmp_path), asked) is True


def test_the_kind_of_candidates_that_reaches_past_the_candidates_asked_for_decides(tmp_path: Path) -> None:
    deeper = (
        anew(noted(tmp_path / "embedded"), SearchHybrid("note", k=2, offset=6, candidates=7)),
        anew(noted(tmp_path / "plain", embedded=False), SearchHybrid("note", k=2, offset=2, candidates=2)),
    )
    assert deeper == (True, True)


@pytest.mark.parametrize(
    "asked",
    [
        SearchHybrid("note", k=2, candidates=2),
        SearchHybrid("note", k=2, offset=2, candidates=8),
        SearchHybrid("note", k=5, offset=5, candidates=9),
        SearchHybrid("note", k=2, offset=9, candidates=2),
        SearchHybrid("note", k=2, offset=20, candidates=2),
        SearchHybrid("pruning", k=1, offset=1, candidates=3),
    ],
)
def test_a_first_page_one_within_the_candidates_of_each_kind_or_one_past_every_result_is_not_ranked_anew(
    tmp_path: Path, asked: SearchHybrid
) -> None:
    assert anew(noted(tmp_path), asked) is False


def test_a_page_whose_copies_of_one_work_widen_its_pool_within_the_candidates_is_said_to_be_ranked_anew(
    tmp_path: Path,
) -> None:
    copies = home_of(tmp_path, COPIES, embedded=Hashed())
    first, deeper = (anew(copies, SearchHybrid("quasar", k=2, offset=offset, candidates=5)) for offset in (0, 2))
    assert (first, deeper) == (False, True)


def test_a_page_cut_short_by_its_budget_while_its_pool_widens_is_said_to_be_ranked_anew(tmp_path: Path) -> None:
    copies, models = home_of(tmp_path, COPIES, embedded=Hashed()), Hashed()
    watching = Watching(clock=lambda: 10.0 if models.reranked else 0.0)
    found = query(copies, SearchHybrid("quasar", k=3, offset=1, candidates=4, budget=1.0), models, watching=watching)
    assert (found.partial, found.ranked_anew) == (True, True)
