import re
from pathlib import Path

import pytest

from sift.api.browsing import BrowseFolder
from sift.api.collections import (
    ActivateCollections,
    Audience,
    CollectionsSwitched,
    DeactivateCollections,
)
from sift.api.documents import GetDocuments, WantedDocument
from sift.api.errors import InvalidRequestError, NotFoundError, Problem
from sift.api.links import FindMentions, FindSimilar
from sift.api.search import SearchKeywords
from sift.api.sharing import ConnectMachine
from sift.app.browsing import browse
from sift.app.collections import activate, deactivate
from sift.app.mentions import mentions
from sift.app.reading_elsewhere import documents_everywhere
from sift.app.search import search
from sift.app.sharing import connect, machine_statuses
from sift.app.similar import similar
from sift.settings import Settings
from tests.machines import HOMES, Away, Meeting, connected, ids, read, watching


def test_documents_of_other_machines_are_read_by_their_ids_with_those_of_this_one(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = read(here, "laptop:notes/robots.md", "mine/robot.md", "LAPTOP:diary/robots.md")
    assert [one.id for one in found.found] == ["mine/robot.md", "laptop:notes/robots.md"]
    assert [one.id for one in found.not_read] == ["laptop:diary/robots.md"]
    assert "robot vacuum broke" in found.found[1].text


def test_documents_all_on_other_machines_are_read_there_and_never_for_another_machine(
    there: Settings, here: Path
) -> None:
    asking = GetDocuments((WantedDocument("laptop:notes/robots.md"),))
    with connected(there, here):
        found = documents_everywhere(here, asking, HOMES, Audience.PEOPLE)
        relayed = documents_everywhere(here, asking, HOMES, Audience.REMOTE_PEOPLE)
    assert [one.id for one in found.found] == ["laptop:notes/robots.md"]
    assert (relayed.found, [one.id for one in relayed.not_read]) == ((), ["laptop:notes/robots.md"])


def test_documents_of_a_machine_out_of_reach_each_say_why_they_were_not_read(there: Settings, here: Path) -> None:
    with connected(there, here):
        pass
    found = read(here, "laptop:notes/robots.md", "laptop:notes/other.md", "mine/robot.md")
    assert [one.id for one in found.found] == ["mine/robot.md"]
    assert [(one.id, one.code) for one in found.not_read] == [
        ("laptop:notes/robots.md", Problem.MACHINE_UNAVAILABLE),
        ("laptop:notes/other.md", Problem.MACHINE_UNAVAILABLE),
    ]


def test_an_id_naming_no_machine_connected_or_a_path_of_this_one_is_read_here(there: Settings, here: Path) -> None:
    with connected(there, here):
        found = read(here, "desk:notes/robots.md", "laptop:/notes/robots.md")
    assert found.found == ()
    assert [one.id for one in found.not_read] == ["desk:notes/robots.md", "laptop:/notes/robots.md"]


def test_a_collection_of_another_machine_deactivated_is_left_out_until_activated(there: Settings, here: Path) -> None:
    switched = CollectionsSwitched(active=False, changed=("laptop:notes",), already=())
    with connected(there, here):
        assert deactivate(here, DeactivateCollections(("laptop:notes", "LAPTOP:notes"))) == switched
        left = search(here, SearchKeywords("robot"), watching())
        assert (ids(left), left.searched) == (["laptop:secret/robots.md", "mine/robot.md"], 2)
        deactivate(here, DeactivateCollections(("laptop:secret",)))
        none = search(here, SearchKeywords("robot"), watching())
        assert (ids(none), none.searched) == (["mine/robot.md"], 1)
        activate(here, ActivateCollections(("laptop:secret",)))
        with pytest.raises(InvalidRequestError, match="the collection laptop:'notes' is inactive"):
            search(here, SearchKeywords("robot", collections=("laptop:notes",)), watching())
        with pytest.raises(InvalidRequestError, match="the collection laptop:'Notes' is inactive"):
            search(here, SearchKeywords("robot", collections=("LAPTOP:Notes",)), watching())
        assert activate(here, ActivateCollections(("laptop:notes",))).changed == ("laptop:notes",)
        assert len(search(here, SearchKeywords("robot"), watching()).hits) == 3


def test_a_machine_named_but_never_connected_is_said_to_be_unknown(here: Path) -> None:
    with pytest.raises(NotFoundError, match="no machine is connected as 'desk'"):
        search(here, SearchKeywords("robot", collections=("desk:notes",)), watching())
    with pytest.raises(NotFoundError, match="no machine is connected as 'desk'"):
        deactivate(here, DeactivateCollections(("desk:notes",)))


def test_related_and_browse_say_a_document_of_another_machine_lies_there(there: Settings, here: Path) -> None:
    said = re.escape("'laptop:notes/robots.md' lies on the machine laptop")
    with connected(there, here):
        with pytest.raises(NotFoundError, match=said):
            similar(here, FindSimilar("laptop:notes/robots.md"), watching=watching())
        with pytest.raises(NotFoundError, match=said):
            mentions(here, FindMentions("laptop:notes/robots.md"), watching())
        with pytest.raises(NotFoundError, match=re.escape("'laptop:notes/' lies on the machine laptop")):
            browse(here, BrowseFolder("laptop:notes"))
        with pytest.raises(NotFoundError, match=re.escape("no note or document 'laptop:notes/robots.md'")):
            similar(here, FindSimilar("laptop:notes/robots.md"), watching=watching(Audience.REMOTE_PEOPLE))
        with pytest.raises(NotFoundError, match="no collection is named 'laptop:notes'"):
            browse(here, BrowseFolder("laptop:notes"), audience=Audience.REMOTE_AGENTS)


def test_an_absolute_path_is_read_here_even_where_a_machine_bears_its_drive_s_name(here: Path) -> None:
    away = Away()
    connect(here, ConnectMachine("c", "https://t0ken.p1n@laptop:8767"), away)
    asking = GetDocuments((WantedDocument("c:/nowhere/a.md"), WantedDocument("c:nowhere/a.md")))
    found = documents_everywhere(here, asking, away, Audience.PEOPLE)
    assert [(one.id, one.code) for one in found.not_read] == [
        ("c:/nowhere/a.md", Problem.UNKNOWN_DOCUMENT),
        ("c:nowhere/a.md", Problem.MACHINE_UNAVAILABLE),
    ]


def test_documents_and_the_status_of_several_machines_are_asked_of_them_at_once(here: Path) -> None:
    for name in ("desk", "laptop"):
        connect(here, ConnectMachine(name, "https://t0ken.p1n@laptop:8767"), Away())
    asking = GetDocuments((WantedDocument("desk:notes/a.md"), WantedDocument("laptop:notes/a.md")))
    found = documents_everywhere(here, asking, Meeting(), Audience.PEOPLE)
    statuses = machine_statuses(here, Meeting(), Audience.AGENTS)
    assert [(one.id, one.text) for one in found.found] == [
        ("desk:notes/a.md", "read on desk for people"),
        ("laptop:notes/a.md", "read on laptop for people"),
    ]
    assert [[each.name for each in one.collections] for one in statuses] == [
        ["notes-of-desk-for-agents"],
        ["notes-of-laptop-for-agents"],
    ]
