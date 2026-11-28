import threading
from collections.abc import Callable
from contextlib import ExitStack
from pathlib import Path

import pytest

from sift.api.collections import Audience
from sift.api.search import SearchHybrid, SearchKeywords, SearchResult, SearchVectors
from sift.app import searching
from sift.app.query import query
from sift.app.search import search
from sift.app.searching import Watching
from sift.app.vsearch import vsearch
from sift.storage.columns import TOUCH_OWNERS
from sift.storage.readers import MOST_READERS_A_STORE, Ahead, ReaderAllowance
from tests.homes import home_of
from tests.models import Hashed
from tests.readers_ahead import KESTRELS, MANY, Counted
from tests.waits import until


def reading_ahead() -> set[threading.Thread]:
    return {thread for thread in threading.enumerate() if thread.name.startswith("sift-ahead")}


def test_each_store_a_search_opens_is_read_ahead_beside_it_and_its_readers_go_with_it(tmp_path: Path) -> None:
    home = home_of(tmp_path, {"notes/a.md": "# A\n\nPigment and binder.\n"})
    before = reading_ahead()
    narrowing = searching.narrowed(home, SearchKeywords("pigment"), Audience.PEOPLE)
    allowance = ReaderAllowance()
    with ExitStack() as cleanup:
        kept = searching.opened(cleanup, narrowing, Watching(readers_ahead=allowance).wants())
        (each,) = kept.searching
        ahead = each.transaction.ahead
        assert isinstance(ahead, Ahead)
        assert (ahead.path, ahead.allowance) == (each.collection.store, allowance)
        ahead.touched(TOUCH_OWNERS, list(range(1, MANY)))
        assert (ahead.held is not None, allowance.out) == (True, MOST_READERS_A_STORE)
    assert (ahead.held, allowance.out) == (None, 0)
    assert until(lambda: not reading_ahead() - before)


def test_what_a_search_wants_carries_what_its_watcher_holds() -> None:
    watching = Watching(readers_ahead=ReaderAllowance())
    wants = watching.wants(keywords=True, model="m", vectors_required=True)
    held = (watching.codes, watching.decoded, watching.readers_ahead)
    assert (wants.keywords, wants.model, wants.vectors_required) == (True, "m", True)
    assert (wants.codes, wants.decoded, wants.readers_ahead) == held


SEARCHES: dict[str, Callable[[Path, Watching], SearchResult]] = {
    "keyword": lambda home, watching: search(home, SearchKeywords("kestrel", k=MANY), watching),
    "semantic": lambda home, watching: vsearch(home, SearchVectors("kestrel", k=MANY), Hashed(), watching=watching),
    "hybrid": lambda home, watching: query(home, SearchHybrid("kestrel", k=MANY), Hashed(), watching=watching),
}


@pytest.mark.parametrize("mode", sorted(SEARCHES))
def test_a_search_reads_ahead_on_readers_its_watcher_allows_and_gives_them_back(tmp_path: Path, mode: str) -> None:
    home, allowance = home_of(tmp_path, KESTRELS, embedded=Hashed()), Counted()
    found = SEARCHES[mode](home, Watching(readers_ahead=allowance))
    assert (len(found.hits), allowance.asked, allowance.out) == (MANY, [MOST_READERS_A_STORE], 0)
