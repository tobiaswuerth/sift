from pathlib import Path

import pytest

from sift.api.errors import Problem
from sift.api.filters import Filter, FilterValue, Operator
from sift.api.notices import Notice
from sift.api.search import SearchKeywords, SearchResult
from sift.app.search import search
from tests.homes import collection, indexed

LACKED = Problem.FIELD_NOT_HELD
SINCE_2023 = Filter("year", Operator.AT_LEAST, ("2023",))


@pytest.fixture
def dated(tmp_path: Path) -> Path:
    home = tmp_path / "home"
    papers = {
        "new.md": "---\npublished: 2024-03-01\n---\nChatbots answer questions about health.\n",
        "old.md": "---\npublished: 2019-05-01\n---\nChatbots of old answered little.\n",
    }
    collection(tmp_path, home, "papers", papers)
    collection(tmp_path, home, "preprints", {"draft.md": "---\ncreated: 2025-01-02\n---\nChatbots in a preprint.\n"})
    indexed(home)
    return home


def searched(home: Path, *filters: Filter) -> SearchResult:
    return search(home, SearchKeywords("chatbots", k=10, filters=filters))


def one(field: str, operator: Operator, *values: FilterValue) -> Filter:
    return Filter(field, operator, values)


def test_a_filter_on_a_field_no_document_holds_rules_each_collection_out_and_says_what_they_hold(dated: Path) -> None:
    found = searched(dated, SINCE_2023)
    assert (found.hits, found.searched, found.ruled_out, found.unsearched) == ((), 0, 2, ())
    assert found.left_out == (
        Notice(
            LACKED, "none of its documents holds the field 'year'", "filter on a field they hold: published", "papers"
        ),
        Notice(
            LACKED, "none of its documents holds the field 'year'", "filter on a field they hold: created", "preprints"
        ),
    )


def test_a_filter_on_a_field_one_collection_holds_searches_it_and_rules_out_the_other(dated: Path) -> None:
    found = searched(dated, one("published", Operator.AT_LEAST, "2023"))
    assert ([hit.id for hit in found.hits], found.searched, found.ruled_out) == (["papers/new.md"], 1, 1)
    assert [(each.collection, each.message) for each in found.left_out] == [
        ("preprints", "none of its documents holds the field 'published'")
    ]


def test_every_field_lacked_is_named(dated: Path) -> None:
    found = searched(dated, SINCE_2023, one("month", Operator.ANY, 3), one("published", Operator.ANY, "x"))
    assert [each.message for each in found.left_out] == [
        "none of its documents holds any of the fields 'year', 'month'",
        "none of its documents holds any of the fields 'year', 'month', 'published'",
    ]


def test_a_negation_of_a_field_no_document_holds_lets_every_document_pass(dated: Path) -> None:
    found = searched(dated, one("year", Operator.NONE, 2023))
    assert (len(found.hits), found.searched, found.ruled_out, found.left_out) == (3, 2, 0, ())


def remedy_for(tmp_path: Path, fields: int) -> str | None:
    home = tmp_path / str(fields)
    many = "".join(f"f{at:02}: {at}\n" for at in range(fields))
    collection(tmp_path, home, f"rich{fields}", {"rich.md": f"---\n{many}---\nChatbots with many fields.\n"})
    indexed(home)
    (said,) = searched(home, SINCE_2023).left_out
    return said.remedy


def test_the_fields_of_a_collection_rich_in_them_are_named_up_to_twenty(tmp_path: Path) -> None:
    named = ", ".join(f"f{at:02}" for at in range(20))
    assert remedy_for(tmp_path, 20) == f"filter on a field they hold: {named}"
    assert remedy_for(tmp_path, 21) == f"filter on a field they hold, such as {named} (21 in all)"


def test_a_collection_without_front_matter_says_so(tmp_path: Path) -> None:
    home = tmp_path / "home"
    collection(tmp_path, home, "plain", {"plain.md": "Chatbots without front matter.\n"})
    indexed(home)
    (said,) = searched(home, SINCE_2023).left_out
    assert said.remedy == "they hold no front matter: search it without filtering on fields"


def test_a_collection_without_documents_yet_is_searched_as_before(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (tmp_path / "empty").mkdir()
    collection(tmp_path, home, "empty", {})
    indexed(home)
    found = searched(home, SINCE_2023)
    assert (found.hits, found.searched, found.ruled_out, found.left_out) == ((), 1, 0, ())


def test_a_name_too_long_to_list_whole_is_cut(tmp_path: Path) -> None:
    home = tmp_path / "home"
    long, short = "x" * 150, "y" * 100
    collection(tmp_path, home, "long", {"long.md": f"---\n{long}: 1\n{short}: 2\n---\nChatbots with a long field.\n"})
    indexed(home)
    (said,) = searched(home, SINCE_2023).left_out
    assert said.remedy == f"filter on a field they hold: {'x' * 99}\N{HORIZONTAL ELLIPSIS}, {short}"
