import contextlib
import stat
from dataclasses import dataclass, field
from pathlib import Path
from typing import override

import pytest

from sift.api.collections import (
    ActivateCollections,
    AddCollection,
    Audience,
    DeactivateCollections,
    SharedCollection,
    ShowStatus,
)
from sift.api.documents import Documents, GetDocuments
from sift.api.errors import InvalidRequestError, NotFoundError, Problem, StoreUnavailableError
from sift.api.links import FindMentions, FindSimilar, Links, ShowLinks
from sift.api.notices import Notice
from sift.api.search import SearchResult
from sift.api.sharing import (
    CandidatesFound,
    CollectionsShared,
    ConnectMachine,
    DisconnectMachine,
    FindCandidates,
    NamedMachine,
    ShareCollections,
    UnshareCollections,
)
from sift.app.collections import activate, add, deactivate, status
from sift.app.sharing import Machines, connect, disconnect, listed, machine_statuses, share, unshare
from sift.storage import database
from sift.storage.catalog import LAYOUT, SHARING, known_collections
from sift.storage.connections import connections
from sift.storage.migrations import migrated
from sift.storage.store_files import CATALOG
from tests.homes import home_of

NOTES = {
    "notes/robots.md": "# Robots\n\nA robot vacuum broke.\n",
    "diary/monday.md": "# Monday\n\nThe robot vacuum broke again.\n",
}


@pytest.fixture
def home(tmp_path: Path) -> Path:
    return home_of(tmp_path, NOTES)


def shared(home: Path) -> dict[str, bool]:
    return {one.name: one.shared for one in known_collections(home)}


def test_no_collection_is_shared_until_it_is_shared_and_none_once_unshared(home: Path) -> None:
    assert shared(home) == {"diary": False, "notes": False}
    assert share(home, ShareCollections(("notes", "Notes"))) == CollectionsShared(
        shared=True, changed=("notes",), already=()
    )
    assert share(home, ShareCollections(("notes",))) == CollectionsShared(shared=True, changed=(), already=("notes",))
    assert shared(home) == {"diary": False, "notes": True}
    assert unshare(home, UnshareCollections(("notes", "diary"))) == CollectionsShared(
        shared=False, changed=("notes",), already=("diary",)
    )
    assert shared(home) == {"diary": False, "notes": False}


def test_sharing_an_unknown_collection_shares_none_of_those_named(home: Path) -> None:
    with pytest.raises(NotFoundError, match="'nope'"):
        share(home, ShareCollections(("notes", "nope")))
    assert shared(home) == {"diary": False, "notes": False}
    with pytest.raises(InvalidRequestError, match="names holds 0"):
        ShareCollections(())


def test_no_catalog_is_made_by_sharing(tmp_path: Path) -> None:
    home = tmp_path / "nowhere"
    with pytest.raises(NotFoundError):
        share(home, ShareCollections(("notes",)))
    assert not home.exists()


def test_sharing_and_activating_are_separate_switches(home: Path) -> None:
    deactivate(home, DeactivateCollections(("notes",)))
    share(home, ShareCollections(("notes",)))
    assert [(one.active, one.shared) for one in known_collections(home) if one.name == "notes"] == [(False, True)]
    activate(home, ActivateCollections(("notes",)))
    unshare(home, UnshareCollections(("notes",)))
    assert [(one.active, one.shared) for one in known_collections(home) if one.name == "notes"] == [(True, False)]


def test_a_shared_collection_added_again_stays_shared(home: Path) -> None:
    share(home, ShareCollections(("notes",)))
    (notes,) = (one for one in known_collections(home) if one.name == "notes")
    add(home, AddCollection(str(notes.folder), agents=False))
    assert shared(home) == {"diary": False, "notes": True}


def test_status_says_which_collections_are_shared(home: Path) -> None:
    share(home, ShareCollections(("diary",)))
    shown = status(home, ShowStatus())
    assert {one.name: one.shared for one in shown.collections} == {"diary": True, "notes": False}


def written_by_sift_3_0(home: Path, tmp_path: Path) -> Path:
    path = home / CATALOG
    with contextlib.closing(database.connect(path, create=True)) as connection, database.writing(connection) as held:
        migrated(held, LAYOUT[: LAYOUT.index(SHARING)], path)
        database.run(
            held,
            "INSERT INTO collections(name, folder, store, choices) VALUES (?, ?, ?, '{}')",
            ("notes", str(tmp_path / "notes"), str(home / "collections" / "notes.sqlite")),
        )
    return path


def test_a_catalog_sift_3_0_wrote_shares_nothing_and_can_share_once_upgraded(tmp_path: Path) -> None:
    home = tmp_path / "home"
    path = written_by_sift_3_0(home, tmp_path)
    path.chmod(stat.S_IREAD)
    try:
        assert (shared(home), connections(home)) == ({"notes": False}, ())
    finally:
        path.chmod(stat.S_IREAD | stat.S_IWRITE)
    assert share(home, ShareCollections(("notes",))).changed == ("notes",)
    assert shared(home) == {"notes": True}


@dataclass
class Sharing(Machines):
    away: bool = False
    asked: list[tuple[NamedMachine, Audience]] = field(default_factory=list[tuple[NamedMachine, Audience]])

    @override
    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]:
        self.asked.append((machine, audience))
        if self.away:
            raise StoreUnavailableError("laptop does not answer", "start it", code=Problem.MACHINE_UNAVAILABLE)
        return (SharedCollection("notes", 1, 2),)

    @override
    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        self.asked.append((machine, audience))
        return CandidatesFound((), None, len(request.collections))

    @override
    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents:
        self.asked.append((machine, audience))
        return Documents((), tuple(Notice(Problem.NOT_FOUND, one.id, None) for one in request.documents))

    @override
    def searched_from(
        self, machine: NamedMachine, request: FindSimilar | FindMentions, audience: Audience
    ) -> SearchResult:
        self.asked.append((machine, audience))
        return SearchResult((), 0, (), scored_by="vectors")

    @override
    def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links:
        self.asked.append((machine, audience))
        return Links(request.id, "A", (), ())


ADDRESS = "https://t0ken.p1n@laptop:8767"


def test_a_machine_may_be_named_as_windows_names_a_device(home: Path) -> None:
    assert connect(home, ConnectMachine("aux", ADDRESS), Sharing()).name == "aux"
    with pytest.raises(InvalidRequestError, match="is no collection name: Windows keeps it for a device"):
        add(home, AddCollection(str(home.parent), name="aux"))


def test_connecting_again_by_a_name_in_another_case_changes_that_connection(home: Path) -> None:
    connect(home, ConnectMachine("laptop", ADDRESS), Sharing())
    connected = connect(home, ConnectMachine("Laptop", "https://n3w.p1n@desk"), Sharing())
    assert (connected.name, connected.url) == ("Laptop", "https://desk:8767")
    assert [(one.name, one.address) for one in connections(home)] == [("Laptop", "https://n3w.p1n@desk")]


def test_a_machine_out_of_reach_is_neither_connected_nor_kept(home: Path) -> None:
    with pytest.raises(StoreUnavailableError, match="laptop does not answer"):
        connect(home, ConnectMachine("laptop", ADDRESS), Sharing(away=True))
    assert connections(home) == ()


def test_each_machine_connected_is_asked_for_the_audience_asking_and_one_away_says_why(home: Path) -> None:
    connect(home, ConnectMachine("laptop", ADDRESS), Sharing())
    asked = Sharing()
    (shown,) = machine_statuses(home, asked, Audience.AGENTS)
    assert (shown.name, shown.url, shown.collections, shown.problem) == (
        "laptop",
        "https://laptop:8767",
        (SharedCollection("notes", 1, 2),),
        None,
    )
    assert [audience for _, audience in asked.asked] == [Audience.AGENTS]
    (away,) = machine_statuses(home, Sharing(away=True), Audience.PEOPLE)
    assert (away.collections, away.problem is not None and away.problem.code) == ((), Problem.MACHINE_UNAVAILABLE)
    assert disconnect(home, DisconnectMachine("LAPTOP")).name == "laptop"
    assert machine_statuses(home, asked, Audience.PEOPLE) == ()


def test_other_machines_are_listed_the_active_collections_shared_alone(home: Path) -> None:
    share(home, ShareCollections(("diary", "notes")))
    deactivate(home, DeactivateCollections(("diary",)))
    assert [one.name for one in listed(home, Audience.REMOTE_PEOPLE).collections] == ["notes"]


def test_other_machines_are_told_the_fields_and_links_of_each_collection_shared(tmp_path: Path) -> None:
    notes = {"notes/a.md": "---\ntags: [x]\n---\n# A\n\nSee [[b]] and [[Gone]].\n", "notes/b.md": "# B\n\nPlain.\n"}
    home = home_of(tmp_path, notes)
    share(home, ShareCollections(("notes",)))
    (one,) = listed(home, Audience.REMOTE_AGENTS).collections
    assert (one.fields, one.links, one.unresolved) == (("tags",), 2, 1)
