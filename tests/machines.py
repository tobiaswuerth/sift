import dataclasses
import threading
from collections.abc import Generator
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import override

from sift.api.collections import (
    Audience,
    SharedCollection,
)
from sift.api.documents import Documents, DocumentText, GetDocuments, WantedDocument
from sift.api.embedding import EmbedCollections
from sift.api.errors import Problem, StoreUnavailableError
from sift.api.links import FindMentions, FindSimilar, Links, ShowLinks
from sift.api.search import SearchResult
from sift.api.sharing import (
    CandidatesFound,
    ConnectMachine,
    FindCandidates,
    NamedMachine,
    SharedCandidate,
)
from sift.app.embedding import embed
from sift.app.reading_elsewhere import documents_everywhere
from sift.app.searching import Watching
from sift.app.sharing import Machines, connect
from sift.remote.homes import HomesOverHttps
from sift.settings import Settings
from tests.homes import quiet
from tests.models import Hashed
from tests.serving import running
from tests.waits import crossed
from tests.workers import working

LOOPBACK = "127.0.0.1"
HOMES = HomesOverHttps()


@contextmanager
def connected(there: Settings, here: Path, far: Hashed | None = None) -> Generator[None]:
    lent = Settings(there.cwd / "worker", None, there.cwd, state=there.cwd / "worker-state")
    with working(lent, far or Hashed()) as worker:
        embed(there.home, EmbedCollections(), quiet, worker.remote())
        with served(dataclasses.replace(there, worker=worker.address), here):
            yield


@contextmanager
def served(there: Settings, here: Path) -> Generator[None]:
    with running(there, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        connect(here, ConnectMachine("laptop", f"https://{shared.key.key}@{LOOPBACK}:{shared.port}"), HOMES)
        yield


def ids(result: SearchResult) -> list[str]:
    return sorted(hit.id for hit in result.hits)


def watching(audience: Audience = Audience.PEOPLE) -> Watching:
    return Watching(audience=audience, machines=HOMES)


def read(here: Path, *ids: str) -> Documents:
    return documents_everywhere(here, GetDocuments(tuple(map(WantedDocument, ids))), HOMES, Audience.PEOPLE)


def _away(machine: NamedMachine, audience: Audience, request: object) -> StoreUnavailableError:
    said = f"{machine.name} does not answer {audience} for {request}"
    return StoreUnavailableError(said, "start it", code=Problem.MACHINE_UNAVAILABLE)


@dataclass
class Away(Machines):
    asked: list[str] = field(default_factory=list[str])
    listed_for: list[Audience] = field(default_factory=list[Audience])

    @override
    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]:
        self.listed_for.append(audience)
        return (SharedCollection(f"notes-of-{machine.name}-for-{audience}", 1, 1),)

    @override
    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        self.asked.append(request.query)
        raise StoreUnavailableError(
            f"{machine.name} does not answer {audience}", "start it", code=Problem.MACHINE_UNAVAILABLE
        )

    @override
    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents:
        raise _away(machine, audience, request)

    @override
    def searched_from(
        self, machine: NamedMachine, request: FindSimilar | FindMentions, audience: Audience
    ) -> SearchResult:
        raise _away(machine, audience, request)

    @override
    def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links:
        raise _away(machine, audience, request)


@dataclass
class Meeting(Machines):
    met: threading.Barrier = field(default_factory=lambda: threading.Barrier(2))

    @override
    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]:
        crossed(self.met)
        return (SharedCollection(f"notes-of-{machine.name}-for-{audience}", 1, 1),)

    @override
    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        crossed(self.met)
        found = SharedCandidate(
            "notes/a.md", "notes", "a.md", "A", 1, 1, 1.0, f"{request.query} on {machine.name} for {audience}", {}, None
        )
        return CandidatesFound((found,), None, 1)

    @override
    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents:
        crossed(self.met)
        text = f"read on {machine.name} for {audience}"
        return Documents(tuple(DocumentText(one.id, "A", text) for one in request.documents), ())

    @override
    def searched_from(
        self, machine: NamedMachine, request: FindSimilar | FindMentions, audience: Audience
    ) -> SearchResult:
        crossed(self.met)
        return SearchResult((), 0, (), scored_by="vectors")

    @override
    def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links:
        crossed(self.met)
        return Links(request.id, "A", (), ())
