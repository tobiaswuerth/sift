from pathlib import Path

import pytest

from sift.api.collections import Counted, ShowStatus
from sift.api.errors import InvalidRequestError, NotFoundError
from sift.api.links import FindMentions, ShowLinks
from sift.api.search import SearchResult
from sift.app.collections import status
from sift.app.documents import documents
from sift.app.links import links
from sift.app.mentions import mentions
from sift.retrieval.keyword.search import Tuning
from tests.damage import damage_pages
from tests.files import write
from tests.homes import asked, collection, indexed

HANS, ACME = "vault/People/Hans Müller.md", "vault/Orgs/Acme AG.md"
ACME_LINK = '"[[Acme AG]]"'


@pytest.fixture
def named(tmp_path: Path) -> Path:
    home = tmp_path / "home"
    collection(
        tmp_path,
        home,
        "vault",
        {
            "People/Hans Müller.md": f"---\naliases: [Hans Mueller]\norg: {ACME_LINK}\n---\nHans Müller, a customer.\n",
            "People/Anna Keller.md": "Anna works with [[Hans Müller]].\n",
            "Orgs/Acme AG.md": "Acme AG is run by [[Hans Müller]]; Hans Müller founded it.\n",
            "Offer.md": "An offer for [[Hans Mueller]] from Acme AG.\n",
        },
    )
    collection(tmp_path, home, "work", {"contract.md": "Hans Müller signed for Acme AG.\n"})
    indexed(home)
    return home


def ids(result: SearchResult) -> list[str]:
    return sorted(hit.id for hit in result.hits)


def test_documents_naming_a_note_without_linking_it_are_found(named: Path) -> None:
    assert ids(mentions(named, FindMentions(HANS))) == ["work/contract.md"]
    assert ids(mentions(named, FindMentions(ACME))) == ["vault/Offer.md", "work/contract.md"]
    assert ids(mentions(named, FindMentions("Hans Mueller"))) == ["work/contract.md"]
    assert ids(mentions(named, FindMentions(HANS, collections=("vault",)))) == []
    (hit,) = mentions(named, FindMentions(HANS)).hits
    assert hit.text is not None
    assert "Hans Müller" in hit.text
    (short,) = mentions(named, FindMentions(HANS, compact=True, fields=("*",))).hits
    assert (short.text, short.fields) == (None, {})


def test_a_note_is_mentioned_by_every_name_it_has(tmp_path: Path) -> None:
    home = tmp_path / "home"
    collection(
        tmp_path,
        home,
        "v",
        {
            "Jürg Bühler.md": '---\ntitle: "Dr. J. Bühler"\naliases: [JB Consulting]\nemails: [jb@example.com]\n---\n',
            "a.md": "Met Juerg Buehler today.",
            "b.md": "Met Jurg Buhler today.",
            "c.md": "Invoice from JB Consulting.",
            "d.md": "Letter to Dr. J. Bühler.",
            "e.md": "Mail from jb@example.com.",
            "f.md": "Nothing about anyone.",
            "AI.md": "",
        },
    )
    indexed(home)
    assert ids(mentions(home, FindMentions("v/Jürg Bühler.md"))) == ["v/a.md", "v/b.md", "v/c.md", "v/d.md"]
    assert "v/e.md" in ids(mentions(home, FindMentions("v/Jürg Bühler.md", also=("emails",))))
    with pytest.raises(InvalidRequestError, match=r"^the note's names are too short to search for: 'AI'$"):
        mentions(home, FindMentions("v/AI.md"))


def test_a_note_without_a_title_field_is_mentioned_by_the_title_of_its_first_heading(tmp_path: Path) -> None:
    home = tmp_path / "home"
    collection(
        tmp_path,
        home,
        "v",
        {
            "2024-03 minutes.md": "# Acme AG\n\nNotes of the meeting.\n",
            "a.md": "Called Acme AG today.",
            "b.md": "Read the 2024-03 minutes today.",
            "c.md": "Nothing about anyone.",
        },
    )
    indexed(home)
    assert ids(mentions(home, FindMentions("v/2024-03 minutes.md"))) == ["v/a.md", "v/b.md"]


def test_mentions_of_what_is_no_note_or_by_no_field_are_refused(named: Path) -> None:
    with pytest.raises(NotFoundError, match="no note or document 'Nobody'"):
        mentions(named, FindMentions("Nobody"))
    with pytest.raises(InvalidRequestError, match=r"names front matter fields, e\.g\. emails, not ' '"):
        mentions(named, FindMentions(HANS, also=(" ",)))
    with pytest.raises(InvalidRequestError, match="also holds an empty text"):
        FindMentions(HANS, also=("",))


def test_a_note_named_by_words_in_more_passages_than_a_search_reads_is_refused_for_its_names(named: Path) -> None:
    with pytest.raises(InvalidRequestError, match=r'"acme ag" reads [0-9] passages, more than the 1') as refused:
        mentions(named, FindMentions(ACME), tuning=Tuning(most_read=1))
    remedy = "search for the rarer words of the note's names yourself"
    assert (refused.value.field, refused.value.remedy) == ("id", f"{remedy}, or search fewer collections")
    with pytest.raises(InvalidRequestError, match='"acme ag" reads') as alone:
        mentions(named, FindMentions(ACME, collections=("work",)), tuning=Tuning(most_read=1))
    assert alone.value.remedy == remedy


def test_a_name_that_starts_like_an_id_is_looked_up_as_a_name(named: Path, tmp_path: Path) -> None:
    write(tmp_path / "vault" / "work" / "Plan.md", "Plan of the work.\n")
    write(tmp_path / "vault" / "Notes.md", "Read the work/Plan today.\n")
    indexed(named)
    assert ids(mentions(named, FindMentions("work/Plan"))) == ["vault/Notes.md"]


def test_a_store_a_name_could_not_be_looked_up_in_is_said(named: Path, tmp_path: Path) -> None:
    collection(tmp_path, named, "other", {"x.md": "Hans Müller again.\n"})
    indexed(named)
    store = named / "collections" / "other.sqlite"
    damage_pages(store)
    found = mentions(named, FindMentions("Hans Mueller", collections=("work",)))
    assert (ids(found), [each.collection for each in found.unsearched]) == (["work/contract.md"], ["other"])
    every = mentions(named, FindMentions("Hans Mueller"))
    assert [each.collection for each in every.unsearched] == ["other"]


def test_a_note_named_by_more_words_than_a_query_takes_is_refused_saying_why(tmp_path: Path) -> None:
    home = tmp_path / "home"
    many = ", ".join(f"name{n} word" for n in range(501))
    collection(tmp_path, home, "v", {"Long.md": f"---\naliases: [{many}]\nmails: [a@example.com]\n---\n"})
    indexed(home)
    for also, remedy in (((), "give it fewer or shorter names"), (("mails",), "name fewer fields to look for too")):
        with pytest.raises(InvalidRequestError, match="the note's names hold more than 1,000 words") as refused:
            mentions(home, FindMentions("v/Long.md", also=also))
        assert refused.value.remedy == remedy


def test_status_counts_the_links_of_each_collection_and_those_leading_nowhere(named: Path, tmp_path: Path) -> None:
    write(tmp_path / "work" / "plan.md", "[[contract]], [[Gone]] and [[gone.md]]\n")
    indexed(named)
    vault, work = (each.contents for each in status(named, ShowStatus()).collections)
    assert isinstance(vault, Counted)
    assert isinstance(work, Counted)
    assert ((vault.links, vault.unresolved), (work.links, work.unresolved)) == ((4, 0), (3, 2))


def test_a_name_of_one_letter_and_signs_is_too_short_and_one_with_umlauts_is_found_both_ways(tmp_path: Path) -> None:
    home = tmp_path / "home"
    files = {"C++.md": "", "Öl.md": "", "a.md": "Wrote C today.", "b.md": "Öl prices rose.", "c.md": "Oel prices fell."}
    collection(tmp_path, home, "v", files)
    indexed(home)
    with pytest.raises(InvalidRequestError, match=r"too short to search for: 'C[+][+]'"):
        mentions(home, FindMentions("v/C++.md"))
    assert ids(mentions(home, FindMentions("v/Öl.md"))) == ["v/b.md", "v/c.md"]


def test_a_record_is_mentioned_by_its_title_and_its_id_is_read_back(tmp_path: Path) -> None:
    home = tmp_path / "home"
    records = '{"id": "p1", "title": "Graph Kernels Survey", "text": "On kernels."}\n'
    records += '{"id": "p2", "title": "Other", "text": "More."}\n'
    files = {"papers.jsonl": records, "x.md": "We read the Graph Kernels Survey.", "y.md": "Papers everywhere."}
    collection(tmp_path, home, "R", files)
    indexed(home)
    assert ids(mentions(home, FindMentions("R/papers.jsonl#p1"))) == ["R/x.md"]
    assert links(home, ShowLinks("R/papers.jsonl#p1")).id == "R/papers.jsonl#p1"
    (found,) = documents(home, asked("R/papers.jsonl#p1")).found
    assert found.id == "R/papers.jsonl#p1"
