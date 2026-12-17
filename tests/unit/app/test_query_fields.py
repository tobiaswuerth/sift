from pathlib import Path

from sift.api.search import SearchHybrid
from sift.app.query import query
from sift.domain.text.json_values import MOST_DEPTH
from tests.homes import home_of
from tests.models import Hashed


def test_a_query_reranks_a_note_whose_field_nests_as_deep_as_a_store_keeps_it(tmp_path: Path) -> None:
    deep = "[" * MOST_DEPTH + "1" + "]" * MOST_DEPTH
    note = f"---\ndeep: {deep}\nword: quasar\n---\n# Deep\n\nA quasar, far.\n"
    home = home_of(tmp_path, {"notes/deep.md": note}, embedded=Hashed())
    found = query(home, SearchHybrid("quasar", fields=("deep",)), Hashed())
    assert [hit.id for hit in found.hits] == ["notes/deep.md"]


def test_a_query_shows_the_reranker_the_values_of_nested_lists_in_order_and_no_null_or_map(tmp_path: Path) -> None:
    note = '---\nwho: [["quasar Ada", null], {"x": "quasar map"}, "quasar Bo"]\n---\n# Deep\n\nA quasar, far.\n'
    home = home_of(tmp_path, {"notes/deep.md": note}, embedded=Hashed())
    models = Hashed()
    query(home, SearchHybrid("quasar none"), models)
    ((_, shown),) = models.reranked
    assert shown == ("Deep\nquasar Ada quasar Bo\n\n# Deep\n\nA quasar, far.",)
