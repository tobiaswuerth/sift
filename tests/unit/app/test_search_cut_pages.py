from collections.abc import Callable
from pathlib import Path

import pytest

from sift.api.search import SearchHybrid, SearchResult, SearchVectors
from sift.app.query import query
from sift.app.searching import Watching
from sift.app.vsearch import vsearch
from tests.homes import home_of
from tests.models import Hashed
from tests.unit.app.test_search_options import later

SHELVES = {f"{shelf}/n{n}.md": f"# {shelf}{n}\n\nalpha topic {shelf} {n}\n" for shelf in "ab" for n in range(3)}

Paged = Callable[[Path, int, int], SearchResult]


def by_meaning(home: Path, k: int, offset: int) -> SearchResult:
    request = SearchVectors("alpha topic", k=k, offset=offset, budget=1.0)
    return vsearch(home, request, Hashed(), watching=Watching(clock=later()))


def by_both(home: Path, k: int, offset: int) -> SearchResult:
    request = SearchHybrid("alpha topic", k=k, offset=offset, budget=1.0)
    return query(home, request, Hashed(), watching=Watching(clock=later()))


@pytest.mark.parametrize("found", [by_meaning, by_both])
@pytest.mark.parametrize("k,offset", [(3, 0), (2, 1)])
def test_a_page_filled_before_its_budget_left_a_collection_unsearched_says_more_may_follow(
    tmp_path: Path, found: Paged, k: int, offset: int
) -> None:
    cut = found(home_of(tmp_path, SHELVES, embedded=Hashed()), k, offset)
    assert (cut.partial, cut.searched, len(cut.hits), cut.more) == (True, 1, k, True)


@pytest.mark.parametrize("found", [by_meaning, by_both])
@pytest.mark.parametrize("k,offset", [(4, 0), (2, 2)])
def test_a_page_its_budget_left_short_says_no_more_follows(tmp_path: Path, found: Paged, k: int, offset: int) -> None:
    cut = found(home_of(tmp_path, SHELVES, embedded=Hashed()), k, offset)
    assert (cut.partial, cut.searched, len(cut.hits), cut.more) == (True, 1, 3 - offset, False)
