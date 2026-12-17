import dataclasses
from pathlib import Path
from typing import TYPE_CHECKING, Literal, cast, override

import pytest

from sift.api.collections import (
    AddCollection,
    Audience,
    DeactivateCollections,
)
from sift.api.embedding import EmbedCollections
from sift.api.errors import InvalidRequestError, NotFoundError, Problem
from sift.api.filters import Filter, Operator
from sift.api.notices import Notice
from sift.api.search import SearchHybrid, SearchKeywords, SearchVectors
from sift.api.sharing import (
    CandidatesFound,
    ConnectMachine,
    FindCandidates,
    NamedMachine,
    ShareCollections,
    SharedCandidate,
)
from sift.api.wire import encoded
from sift.app.candidates import candidates
from sift.app.collections import add, deactivate
from sift.app.elsewhere import elsewhere
from sift.app.embedding import embed
from sift.app.query import query
from sift.app.search import search
from sift.app.searching import Watching
from sift.app.sharing import connect, share
from sift.app.vector_candidates import cosines, query_vector
from sift.app.vsearch import vsearch
from sift.domain.text.json_values import MOST_DEPTH, depth
from sift.remote.homes import HomesOverHttps
from sift.settings import Settings
from tests.files import write
from tests.homes import indexed, quiet
from tests.machines import Away, Meeting, connected, ids, served, watching
from tests.models import Hashed
from tests.workers import working

if TYPE_CHECKING:
    from sift.api.fields import FieldValue


def test_a_keyword_search_finds_in_the_collections_other_machines_share_too(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = search(here, SearchKeywords("robot"), watching())
    assert ids(found) == ["laptop:notes/robots.md", "laptop:secret/robots.md", "mine/robot.md"]
    assert (found.searched, found.unsearched, found.partial) == (3, (), False)
    scores = [hit.score for hit in found.hits]
    assert scores == sorted(scores, reverse=True)
    assert {hit.collection for hit in found.hits} == {"mine", "laptop:notes", "laptop:secret"}


def test_a_field_of_another_machine_nested_as_deep_as_its_store_keeps_it_comes_back_whole(
    there: Settings, here: Path, tmp_path: Path
) -> None:
    nesting = "[" * MOST_DEPTH + "]" * MOST_DEPTH
    write(
        tmp_path / "far" / "notes" / "robots.md", f"---\ndeep: {nesting}\n---\n# Robots in notes\n\nThe robot vacuum.\n"
    )
    indexed(there.home)
    with connected(there, here):
        found = search(here, SearchKeywords("robot", fields=("deep",)), watching())
    (hit,) = [each for each in found.hits if each.id == "laptop:notes/robots.md"]
    shown = cast("dict[str, FieldValue]", cast("dict[str, object]", encoded(hit))["fields"])
    assert depth(shown["deep"]) == MOST_DEPTH


def test_a_compact_search_leaves_out_the_text_of_every_hit_wherever_it_lies(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = search(here, SearchKeywords("robot", compact=True), watching())
        meant = vsearch(here, SearchVectors("robot", compact=True), Hashed(), watching=watching())
        asked = query(here, SearchHybrid("robot", compact=True), Hashed(), watching=watching())
    for each in (found, meant, asked):
        assert sorted((hit.id, hit.text) for hit in each.hits if ":" in hit.id) == [
            ("laptop:notes/robots.md", None),
            ("laptop:secret/robots.md", None),
        ]


@pytest.mark.parametrize("far", [Hashed(), Hashed(name="far-words", width=32)], ids=["same", "other"])
def test_a_passage_of_another_machine_scores_as_the_same_passage_of_this_one(
    there: Settings, here: Path, tmp_path: Path, far: Hashed
) -> None:
    twin = "---\nyear: 2024\n---\n# Robots in notes\n\nThe robot vacuum broke.\n"
    write(tmp_path / "near" / "twin" / "robots.md", twin)
    add(here, AddCollection(str(tmp_path / "near" / "twin")))
    indexed(here)
    embed(here, EmbedCollections(), quiet, Hashed())
    with connected(there, here, far):
        meant = vsearch(here, SearchVectors("robot vacuum"), Hashed(), watching=watching())
        asked = query(here, SearchHybrid("robot vacuum broke"), Hashed(scored=True), watching=watching())
        bare = query(here, SearchHybrid("robot vacuum broke", compact=True), Hashed(scored=True), watching=watching())
    for each in (meant, asked, bare):
        scores = {hit.id: hit.score for hit in each.hits}
        assert scores["laptop:notes/robots.md"] == pytest.approx(scores["twin/robots.md"])
    assert len({round(hit.score, 4) for hit in asked.hits}) > 1


def test_with_this_machine_s_collections_all_inactive_other_machines_are_searched_alone(
    there: Settings, here: Path
) -> None:
    deactivate(here, DeactivateCollections(("mine",)))
    with connected(there, here):
        found = (
            search(here, SearchKeywords("robot"), watching()),
            vsearch(here, SearchVectors("robot vacuum"), Hashed(), watching=watching()),
            query(here, SearchHybrid("robot vacuum"), Hashed(), watching=watching()),
        )
    for each in found:
        assert ids(each) == ["laptop:notes/robots.md", "laptop:secret/robots.md"]
    with pytest.raises(InvalidRequestError, match="no collection is active"):
        search(here, SearchKeywords("robot"), Watching())
    with connected(there, here), pytest.raises(InvalidRequestError, match="'mine' is inactive"):
        search(here, SearchKeywords("robot", collections=("mine", "laptop:notes")), watching())


def test_front_matter_of_another_machine_is_shown_and_sorted_by_as_this_one_s(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = search(here, SearchKeywords("robot", fields=("year",), sort="-year"), watching())
    assert [(hit.id, hit.fields) for hit in found.hits][2:] == [("mine/robot.md", {})]
    assert sorted((hit.id, hit.fields) for hit in found.hits[:2]) == [
        ("laptop:notes/robots.md", {"year": 2024}),
        ("laptop:secret/robots.md", {"year": 2024}),
    ]


class Cut(HomesOverHttps):
    @override
    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        said = f"{machine.name} ran out of time for {request.query} for {audience}"
        late = Notice(Problem.BUSY, said, "ask again", "notes")
        found = SharedCandidate("notes/robots.md", "notes", "robots.md", "Robots", 1, 3, 9.0, "robot", {}, None)
        return CandidatesFound((found,), None, 2, cut=True, left_out=(late,))


def test_what_another_machine_left_out_is_said_with_its_name_and_the_search_is_partial(
    there: Settings, here: Path
) -> None:
    with connected(there, here):
        found = search(here, SearchKeywords("robot"), Watching(machines=Cut()))
    assert (found.partial, found.searched) == (True, 3)
    assert [hit.id for hit in found.hits] == ["laptop:notes/robots.md", "mine/robot.md"]
    (late,) = found.unsearched
    assert (late.collection, late.code) == ("laptop:notes", Problem.BUSY)


def test_a_machine_without_vectors_answers_a_hybrid_search_by_keywords_to_be_reranked(
    there: Settings, here: Path, tmp_path: Path
) -> None:
    write(tmp_path / "near" / "twin" / "robots.md", "# Robots in notes\n\nThe robot vacuum broke.\n")
    add(here, AddCollection(str(tmp_path / "near" / "twin")))
    indexed(here)
    embed(here, EmbedCollections(), quiet, Hashed())
    with served(there, here):
        found = query(here, SearchHybrid("robot vacuum broke"), Hashed(scored=True), watching=watching())
    scores = {hit.id: hit.score for hit in found.hits}
    assert sorted(scores) == ["laptop:notes/robots.md", "laptop:secret/robots.md", "mine/robot.md", "twin/robots.md"]
    assert scores["laptop:notes/robots.md"] == pytest.approx(scores["twin/robots.md"])
    assert found.scored_by == "reranker"


def test_a_page_past_the_candidates_of_another_machine_is_said_to_be_ranked_anew(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = query(here, SearchHybrid("robot vacuum", k=1, offset=1, candidates=1), Hashed(), watching=watching())
    assert (len(found.hits), found.ranked_anew) == (1, True)


def test_a_path_and_filters_narrow_what_other_machines_find_as_they_narrow_this_one_s(
    there: Settings, here: Path
) -> None:
    late = (Filter("year", Operator.AT_LEAST, (2025,)),)
    with connected(there, here):
        globbed = search(here, SearchKeywords("robot", path="robots.*"), watching())
        mine = search(here, SearchKeywords("robot", path="robot.*"), watching())
        filtered = search(here, SearchKeywords("robot", filters=late), watching())
        meant = vsearch(here, SearchVectors("robot", path="robots.*"), Hashed(), watching=watching())
        asked = query(here, SearchHybrid("robot", filters=late), Hashed(), watching=watching())
    assert ids(globbed) == ids(meant) == ["laptop:notes/robots.md", "laptop:secret/robots.md"]
    assert ids(filtered) == ids(asked) == []
    assert ids(mine) == ["mine/robot.md"]


def test_every_passage_of_another_machine_is_found_when_every_passage_is_asked_for(
    there: Settings, here: Path, tmp_path: Path
) -> None:
    parts = "\n\n".join(f"## Part {at}\n\n" + " ".join(["robot vacuum part"] * 300) for at in range(4))
    write(tmp_path / "far" / "notes" / "long.md", f"# Long robots\n\n{parts}\n")
    indexed(there.home)
    with connected(there, here):
        each = search(here, SearchKeywords("vacuum", k=50, all_passages=True), watching())
        best = search(here, SearchKeywords("vacuum", k=50), watching())
    long = [hit for hit in each.hits if hit.id == "laptop:notes/long.md"]
    assert (len(long) > 1, [hit.id for hit in best.hits].count("laptop:notes/long.md")) == (True, 1)


def test_naming_a_collection_searches_it_alone_wherever_it_lies(there: Settings, here: Path) -> None:
    with connected(there, here):
        elsewhere = search(here, SearchKeywords("robot", collections=("laptop:notes",)), watching())
        mine = search(here, SearchKeywords("robot", collections=("mine",)), watching())
        both = search(here, SearchKeywords("robot", collections=("mine", "laptop:notes")), watching())
    assert (ids(elsewhere), ids(mine)) == (["laptop:notes/robots.md"], ["mine/robot.md"])
    assert ids(both) == ["laptop:notes/robots.md", "mine/robot.md"]


def test_a_semantic_search_finds_by_meaning_in_what_other_machines_share_too(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = vsearch(here, SearchVectors("robot vacuum"), Hashed(), watching=watching())
    assert ids(found) == ["laptop:notes/robots.md", "laptop:secret/robots.md", "mine/robot.md"]
    scores = [hit.score for hit in found.hits]
    assert scores == sorted(scores, reverse=True)


def test_passages_another_machine_scored_with_another_model_are_scored_here_anew(there: Settings, here: Path) -> None:
    models = Hashed()
    with connected(there, here, Hashed(name="far-words", width=32)):
        found = vsearch(here, SearchVectors("robot vacuum"), models, watching=watching())
    asked = query_vector(models, "robot vacuum")
    expected = {hit.id: cosines(models, asked, [hit.text or ""])[0] for hit in found.hits if ":" in hit.id}
    assert {hit.id: hit.score for hit in found.hits if ":" in hit.id} == pytest.approx(expected)
    assert ids(found) == ["laptop:notes/robots.md", "laptop:secret/robots.md", "mine/robot.md"]


def test_agents_find_nothing_another_machine_keeps_from_agents(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = search(here, SearchKeywords("robot"), watching(Audience.AGENTS))
    assert ids(found) == ["laptop:notes/robots.md", "mine/robot.md"]


def test_a_hybrid_search_reranks_what_other_machines_found_with_its_own(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = query(here, SearchHybrid("robot vacuum"), Hashed(), watching=watching())
    assert ids(found) == ["laptop:notes/robots.md", "laptop:secret/robots.md", "mine/robot.md"]
    assert found.scored_by == "reranker"
    scores = [hit.score for hit in found.hits]
    assert scores == sorted(scores, reverse=True)


def test_a_machine_out_of_reach_leaves_its_collections_unsearched_and_says_why(there: Settings, here: Path) -> None:
    with connected(there, here):
        pass
    found = search(here, SearchKeywords("robot"), watching())
    assert ids(found) == ["mine/robot.md"]
    (away,) = found.unsearched
    assert (away.collection, "laptop" in away.message) == ("laptop", True)


class Everywhere(HomesOverHttps):
    @override
    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        said = f"{request.query} for {audience} on {machine.name}"
        found = SharedCandidate("notes/robots.md", "notes", "robots.md", "Robots", 1, 3, 9.0, said, {}, None)
        return CandidatesFound((found,), None, 1)


@pytest.mark.parametrize("mode", ["keyword", "semantic", "hybrid"])
def test_a_machine_asked_by_another_answers_from_its_own_collections_alone(
    there: Settings, here: Path, mode: Literal["keyword", "semantic", "hybrid"]
) -> None:
    with connected(there, here):
        pass
    share(here, ShareCollections(("mine",)))
    asked = Watching(audience=Audience.REMOTE_PEOPLE, machines=Everywhere())
    found = candidates(here, FindCandidates("robot vacuum", mode=mode), Hashed(), asked)
    assert [one.id for one in found.found] == ["mine/robot.md"]


def test_a_machine_that_did_not_answer_is_asked_no_more_within_one_search(here: Path) -> None:
    away = Away()
    connect(here, ConnectMachine("laptop", "https://t0ken.p1n@laptop:8767"), away)
    others = elsewhere(here, SearchKeywords("robot"), "keyword", Watching(machines=away), None)
    assert others is not None
    found = [others.found(wanted) for wanted in (11, 22, 44)]
    assert (away.asked, [len(each.retrieved) for each in found]) == (["robot"], [0, 0, 0])
    (said,) = others.reached().unsearched
    assert (said.collection, said.code) == ("laptop", Problem.MACHINE_UNAVAILABLE)


def test_the_machines_a_search_asks_are_asked_at_once(here: Path) -> None:
    for name in ("desk", "laptop"):
        connect(here, ConnectMachine(name, "https://t0ken.p1n@laptop:8767"), Away())
    found = search(here, SearchKeywords("robot"), Watching(machines=Meeting()))
    assert ids(found) == ["desk:notes/a.md", "laptop:notes/a.md", "mine/robot.md"]


def test_as_many_results_as_a_search_may_ask_for_are_asked_of_other_machines_too(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = search(here, SearchKeywords("robot", k=10_000), watching())
    assert len(found.hits) == 3


def test_a_collection_named_there_is_searched_alone_though_others_there_are_deactivated_here(
    there: Settings, here: Path
) -> None:
    share(there.home, ShareCollections(("diary",)))
    with connected(there, here):
        deactivate(here, DeactivateCollections(("laptop:diary",)))
        found = search(here, SearchKeywords("robot", collections=("laptop:notes",)), watching())
    assert (ids(found), found.searched) == (["laptop:notes/robots.md"], 1)


def test_passages_of_another_model_are_weighed_by_their_cosine_here_with_no_vectors_here(
    there: Settings, here: Path, tmp_path: Path
) -> None:
    pair = {"a.md": "robot vacuum alpha beta", "b.md": "robot vacuum gamma delta", "c.md": "robot only here today"}
    for name, text in pair.items():
        write(tmp_path / "far" / "pair" / name, f"# {name}\n\n{text}\n")
    add(there.home, AddCollection(str(tmp_path / "far" / "pair")))
    indexed(there.home)
    share(there.home, ShareCollections(("pair",)))
    deactivate(here, DeactivateCollections(("mine",)))
    with connected(there, here, Hashed(name="far-words", width=32)):
        found = query(
            here, SearchHybrid("robot vacuum", collections=("laptop:pair",)), Hashed(scored=True), watching=watching()
        )
    scores = {hit.id: hit.score for hit in found.hits}
    assert scores["laptop:pair/a.md"] != pytest.approx(scores["laptop:pair/b.md"])


def test_a_machine_without_vectors_claims_no_cosines_though_it_names_this_machine_s_model(
    there: Settings, here: Path, tmp_path: Path
) -> None:
    write(tmp_path / "near" / "twin" / "robots.md", "# Robots in notes\n\nThe robot vacuum broke.\n")
    add(here, AddCollection(str(tmp_path / "near" / "twin")))
    indexed(here)
    embed(here, EmbedCollections(), quiet, Hashed())
    lent = Settings(there.cwd / "worker", None, there.cwd, state=there.cwd / "worker-state")
    with working(lent, Hashed()) as worker, served(dataclasses.replace(there, worker=worker.address), here):
        found = query(here, SearchHybrid("robot vacuum broke"), Hashed(scored=True), watching=watching())
    scores = {hit.id: hit.score for hit in found.hits}
    assert scores["laptop:notes/robots.md"] == pytest.approx(scores["twin/robots.md"])


@pytest.mark.parametrize("links_to, linked_from", [(("My robot",), ()), ((), ("My robot",))])
@pytest.mark.parametrize("named", [("laptop:notes",), ()])
def test_notes_linked_are_found_on_the_machine_searched_not_on_this_one(
    there: Settings, here: Path, links_to: tuple[str, ...], linked_from: tuple[str, ...], named: tuple[str, ...]
) -> None:
    if not named:
        deactivate(here, DeactivateCollections(("mine",)))
    asked = SearchKeywords("robot", collections=named, links_to=links_to, linked_from=linked_from)
    with connected(there, here):
        found = search(here, asked, watching())
    (said,) = found.unsearched
    assert (found.hits, said.collection, "My robot" in said.message) == ((), "laptop", True)


@pytest.mark.parametrize("hybrid", [False, True], ids=["keyword", "hybrid"])
def test_collections_another_machine_rules_out_by_the_links_are_counted_here(
    there: Settings, here: Path, *, hybrid: bool
) -> None:
    named, linked = ("laptop:notes",), ("notes/robots.md",)
    with connected(there, here):
        found = (
            query(here, SearchHybrid("robot", collections=named, linked_from=linked), Hashed(), watching=watching())
            if hybrid
            else search(here, SearchKeywords("robot", collections=named, linked_from=linked), watching())
        )
    assert (found.hits, found.searched, found.ruled_out, found.unsearched) == ((), 0, 1, ())


@pytest.mark.parametrize("hybrid", [False, True], ids=["keyword", "hybrid"])
def test_collections_another_machine_rules_out_by_a_field_none_holds_are_counted_here_not_said_unsearched(
    there: Settings, here: Path, *, hybrid: bool
) -> None:
    named, lacked = ("laptop:notes",), (Filter("nosuch", Operator.AT_LEAST, ("1",)),)
    with connected(there, here):
        found = (
            query(here, SearchHybrid("robot", collections=named, filters=lacked), Hashed(), watching=watching())
            if hybrid
            else search(here, SearchKeywords("robot", collections=named, filters=lacked), watching())
        )
    assert (found.hits, found.searched, found.ruled_out, found.unsearched) == ((), 0, 1, ())


def test_a_note_only_another_machine_holds_rules_this_machine_s_collections_out_of_a_search_of_both(
    there: Settings, here: Path
) -> None:
    asked = SearchKeywords("robot", collections=("mine", "laptop:notes"), links_to=("notes/robots.md",))
    with connected(there, here):
        found = search(here, asked, watching())
        with pytest.raises(NotFoundError, match="lies on the machine laptop"):
            search(here, dataclasses.replace(asked, links_to=("laptop:notes/robots.md",)), watching())
    assert (found.hits, found.searched, found.ruled_out, found.unsearched) == ((), 0, 2, ())
    with pytest.raises(NotFoundError, match=r"no note or document 'notes/robots\.md'"):
        search(here, dataclasses.replace(asked, collections=("mine",)), watching())
