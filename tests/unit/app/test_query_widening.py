import json
from pathlib import Path

from sift.api.search import MOST_HITS, SearchHybrid
from sift.app.query import query
from tests.homes import home_of
from tests.models import Hashed


def test_a_query_whose_candidates_are_copies_of_one_work_past_the_most_hits_is_partial(tmp_path: Path) -> None:
    copies = "".join(
        json.dumps({"id": f"c{n}", "doi": "10.1000/same", "text": "quasar light"}) + "\n" for n in range(MOST_HITS + 2)
    )
    home = home_of(
        tmp_path,
        {"notes/copies.jsonl": copies, "notes/other.md": "---\ndoi: 10.1000/other\n---\n# Other\n\nA quasar, far.\n"},
        embedded=Hashed(),
    )
    found = query(home, SearchHybrid("quasar", k=2, candidates=4, compact=True), Hashed())
    assert (found.partial, len(found.hits) <= 2) == (True, True)
