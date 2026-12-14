from dataclasses import dataclass, field
from pathlib import Path
from typing import override

import pytest

from sift.api.collections import AddCollection, Audience, MachineStatus, SharedCollection, ShowStatus
from sift.api.documents import Documents, GetDocuments
from sift.api.errors import InvalidRequestError, NotFoundError, Problem, StoreUnavailableError
from sift.api.links import FindMentions, FindSimilar, LinkIn, LinkOut, Links, ShowLinks
from sift.api.search import Hit, SearchResult
from sift.api.sharing import CandidatesFound, ConnectMachine, FindCandidates, NamedMachine
from sift.app.collections import add
from sift.app.related_elsewhere import links_there, searched_there
from sift.app.sharing import Machines, connect, shown_shared
from sift.interfaces.acts.acting import Acting
from sift.interfaces.acts.collections import STATUS
from sift.settings import Settings
from sift.storage.connections import switch_elsewhere
from tests.files import write
from tests.homes import quiet
from tests.models import Hashed

ADDRESS = "https://t0ken.p1n@laptop:8767"
SHARED = (SharedCollection("notes", 2, 3), SharedCollection("diary", 1, 1))


def hit(collection: str, path: str) -> Hit:
    return Hit(f"{collection}/{path}", collection, path, path, 1, 1, 0.5, None, also=(f"copy/{path}",))


@dataclass
class Holding(Machines):
    asked: list[object] = field(default_factory=list[object])
    away: bool = False

    @override
    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]:
        if self.away:
            raise StoreUnavailableError("laptop sleeps", "wake it", code=Problem.MACHINE_UNAVAILABLE)
        return SHARED

    @override
    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        raise AssertionError(request)

    @override
    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents:
        raise AssertionError(request)

    @override
    def searched_from(
        self, machine: NamedMachine, request: FindSimilar | FindMentions, audience: Audience
    ) -> SearchResult:
        self.asked.append(request)
        if request.id == "notes/gone.md":
            raise NotFoundError("no note or document 'notes/gone.md'", "search for it", "id")
        return SearchResult((hit("notes", "b.md"), hit("diary", "c.md")), 2, (), scored_by="vectors")

    @override
    def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links:
        self.asked.append(request)
        out = (LinkOut(3, "b", None, None, "name", "notes/b.md", "B", ("notes/b.md", "diary/b.md"), "notes/m.md"),)
        unresolved = LinkOut(4, "gone", None, None, "unresolved", None, None, (), None)
        into = (LinkIn("notes/c.md", "C", (), None),)
        return Links(request.id, "A", (*out, unresolved), into)


@pytest.fixture
def home(tmp_path: Path) -> Path:
    home = tmp_path / "home"
    write(tmp_path / "local" / "n.md", "# N\n\nA note.\n")
    add(home, AddCollection(str(tmp_path / "local")))
    connect(home, ConnectMachine("laptop", ADDRESS), Holding())
    return home


def test_similar_and_mentions_of_a_document_on_another_machine_are_found_there(home: Path) -> None:
    machines = Holding()
    asked = FindSimilar(
        "laptop:notes/a.md",
        collections=("laptop:notes", "here"),
        links_to=("LAPTOP:notes/x.md",),
        linked_from=("laptop:y",),
    )
    found = searched_there(home, asked, machines, Audience.AGENTS)
    assert found is not None
    assert [(each.id, each.collection, each.also) for each in found.hits] == [
        ("laptop:notes/b.md", "laptop:notes", ("laptop:copy/b.md",)),
        ("laptop:diary/c.md", "laptop:diary", ("laptop:copy/c.md",)),
    ]
    assert machines.asked == [
        FindSimilar("notes/a.md", collections=("notes", "here"), links_to=("notes/x.md",), linked_from=("y",))
    ]
    switch_elsewhere(home, ("laptop:diary",), active=False)
    mentioned = searched_there(home, FindMentions("laptop:notes/a.md"), machines, Audience.PEOPLE)
    assert mentioned is not None
    assert [each.id for each in mentioned.hits] == ["laptop:notes/b.md"]


def test_what_another_machine_refuses_names_the_document_as_asked_here(home: Path) -> None:
    with pytest.raises(NotFoundError) as refused:
        searched_there(home, FindSimilar("laptop:notes/gone.md"), Holding(), Audience.AGENTS)
    assert (refused.value.message, refused.value.remedy, refused.value.field) == (
        "no note or document 'laptop:notes/gone.md'",
        "search for it",
        "id",
    )


def test_a_document_of_a_collection_deactivated_here_is_refused_as_one_of_this_machine_would_be(
    home: Path,
) -> None:
    switch_elsewhere(home, ("laptop:notes",), active=False)
    for asked in (
        lambda: searched_there(home, FindMentions("laptop:Notes/a.md"), Holding(), Audience.AGENTS),
        lambda: links_there(home, ShowLinks("laptop:notes/a.md"), Holding(), Audience.AGENTS),
    ):
        with pytest.raises(InvalidRequestError) as refused:
            asked()
        assert refused.value.code is Problem.INACTIVE_COLLECTION


def test_the_links_of_a_note_on_another_machine_are_read_there(home: Path) -> None:
    found = links_there(home, ShowLinks("laptop:notes/a.md"), Holding(), Audience.AGENTS)
    assert found is not None
    assert found.id == "laptop:notes/a.md"
    assert found.out is not None
    assert found.into is not None
    resolved, unresolved = found.out
    assert (resolved.id, resolved.ambiguous, resolved.through) == (
        "laptop:notes/b.md",
        ("laptop:notes/b.md", "laptop:diary/b.md"),
        "laptop:notes/m.md",
    )
    assert (unresolved.id, unresolved.through) == (None, None)
    assert [(each.id, each.through) for each in found.into] == [("laptop:notes/c.md", None)]


@pytest.mark.parametrize(
    "spec, audience",
    [
        ("notes/a.md", Audience.AGENTS),
        ("nowhere:notes/a.md", Audience.AGENTS),
        ("laptop:notes/a.md", Audience.REMOTE_AGENTS),
    ],
)
def test_what_lies_here_or_is_asked_from_another_machine_is_read_here(
    home: Path, spec: str, audience: Audience
) -> None:
    assert searched_there(home, FindSimilar(spec), Holding(), audience) is None
    assert links_there(home, ShowLinks(spec), Holding(), audience) is None


def test_none_comes_back_where_a_machine_answers_links_without_its_directions(home: Path) -> None:
    @dataclass
    class Bare(Holding):
        @override
        def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links:
            return Links(request.id, "A", None, None)

    found = links_there(home, ShowLinks("laptop:notes/a.md"), Bare(), Audience.AGENTS)
    assert found is not None
    assert (found.out, found.into) == (None, None)


def acting(home: Path, audience: Audience, machines: Machines) -> Acting:
    settings = Settings(home=home, user=None, cwd=home)
    return Acting(settings, quiet, float, Hashed, audience, machines=machines)


def test_an_agent_sees_what_connected_machines_share_and_may_name_it(home: Path) -> None:
    shown = STATUS.run(acting(home, Audience.AGENTS, Holding()), ShowStatus())
    assert [(each.name, [one.name for one in each.collections]) for each in shown.machines] == [
        ("laptop", ["notes", "diary"])
    ]
    named = STATUS.run(acting(home, Audience.AGENTS, Holding()), ShowStatus(("laptop:Notes",)))
    assert (named.collections, [one.name for one in named.machines[0].collections]) == ((), ["notes"])
    both = STATUS.run(acting(home, Audience.AGENTS, Holding()), ShowStatus(("local", "laptop:notes")))
    assert ([one.name for one in both.collections], [one.name for one in both.machines[0].collections]) == (
        ["local"],
        ["notes"],
    )
    assert STATUS.run(acting(home, Audience.AGENTS, Holding()), ShowStatus(("local",))).machines == ()
    with pytest.raises(NotFoundError, match="shares no collection named 'gone'"):
        STATUS.run(acting(home, Audience.AGENTS, Holding()), ShowStatus(("laptop:gone",)))
    asleep = STATUS.run(acting(home, Audience.AGENTS, Holding(away=True)), ShowStatus(("laptop:gone",)))
    assert (asleep.machines[0].collections, asleep.machines[0].problem is not None) == ((), True)
    assert not STATUS.run(acting(home, Audience.REMOTE_AGENTS, Holding()), ShowStatus()).machines


def test_naming_a_machine_not_connected_says_so(home: Path) -> None:
    statuses = (MachineStatus("laptop", "https://laptop:8767", SHARED), MachineStatus("tablet", "https://t:1", SHARED))
    assert [one.name for one in shown_shared(home, statuses, ("laptop:notes",))] == ["laptop"]
    with pytest.raises(NotFoundError):
        shown_shared(home, statuses, ("tablet:notes",))
