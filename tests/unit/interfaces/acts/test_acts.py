import dataclasses
import json
from collections.abc import Callable
from functools import partial
from pathlib import Path
from typing import cast, get_type_hints

import pytest

from sift.api.board import HomeBoard, ShowBoard
from sift.api.browsing import BrowseFolder
from sift.api.collections import AddCollection, Audience, ShowStatus
from sift.api.documents import GetDocuments, WantedDocument
from sift.api.embedding import CollectionEmbedded, EmbedCollections, Embedded, EmbedResult
from sift.api.errors import InvalidRequestError, ModelUnavailableError, NotFoundError
from sift.api.jobs import ListJobs, ServedJob
from sift.api.links import FindMentions, FindSimilar, ListUnresolved, ShowLinks
from sift.api.reindexing import ReindexFiles
from sift.api.search import SearchHybrid, SearchKeywords, SearchResult, SearchVectors
from sift.api.serving import MachineAddress
from sift.api.sharing import ConnectMachine, FindCandidates, ListShared
from sift.api.wire import encoded
from sift.app.collections import add
from sift.app.embedding import embed
from sift.app.sharing import connect
from sift.inference.loading import Deferred
from sift.inference.remote import Remote
from sift.inference.worker_ocr import RemoteOcr
from sift.interfaces.acts import collections, indexing, jobs, links, searching, sharing, watching
from sift.interfaces.acts.acting import Act, Acting, fresh_models, no_job
from sift.interfaces.acts.collections import BROWSE, GET, STATUS
from sift.interfaces.acts.indexing import REINDEX, readers_of
from sift.interfaces.acts.jobs import JOBS
from sift.interfaces.acts.links import LINKS, UNRESOLVED
from sift.interfaces.acts.searching import MENTIONS, QUERY, SEARCH, SIMILAR, VSEARCH
from sift.interfaces.acts.sharing import CANDIDATES, LIST_SHARED
from sift.interfaces.acts.watching import BOARD
from sift.interfaces.server.handled import HANDLED, for_agents, for_pages
from sift.interfaces.server.shared import SHARED_HANDLED
from sift.settings import Settings
from sift.storage.readers import MOST_READERS_A_STORE
from tests.files import write
from tests.homes import collection, home_of, indexed, quiet
from tests.machines import Away
from tests.models import Hashed
from tests.readers_ahead import KESTRELS, MANY, Counted
from tests.serving import VERSION
from tests.workers import LOOPBACK, nobody_listens

ACTS: list[Act[object, object]] = [
    value
    for module in (collections, indexing, jobs, links, searching, sharing, watching)
    for value in cast("dict[str, object]", vars(module)).values()
    if isinstance(value, Act)
]


def test_every_act_served_names_the_answer_its_run_gives() -> None:
    assert sorted(act.name for act in ACTS) == sorted({*for_agents(HANDLED), *for_pages(HANDLED), *SHARED_HANDLED})
    assert [act.name for act in ACTS if act.answer != get_type_hints(act.run)["return"]] == []


@pytest.fixture
def agents(tmp_path: Path) -> Acting:
    home = tmp_path / "home"
    collection(tmp_path, home, "open", {"Plan.md": "Note: the plan of Kestrel.\n"})
    write(tmp_path / "hidden" / "Secret.md", "Note: Kestrel is the secret project.\n")
    add(home, AddCollection(str(tmp_path / "hidden"), agents=False))
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())
    settings = Settings(home=home, user=None, cwd=tmp_path)
    return Acting(settings, quiet, float, Hashed, Audience.AGENTS)


def _hits(result: object) -> list[str]:
    assert isinstance(result, SearchResult)
    return [hit.id for hit in result.hits]


def test_every_act_an_agent_reaches_keeps_to_the_collections_it_may_see(agents: Acting) -> None:
    searched = (
        SEARCH.run(agents, SearchKeywords("Kestrel")),
        VSEARCH.run(agents, SearchVectors("Kestrel")),
        QUERY.run(agents, SearchHybrid("Kestrel")),
    )
    assert [_hits(each) for each in searched] == [["open/Plan.md"]] * 3
    assert [one.name for one in STATUS.run(agents, ShowStatus()).collections] == ["open"]
    assert GET.run(agents, GetDocuments((WantedDocument("hidden/Secret.md"),))).found == ()
    hidden = "hidden/Secret.md"
    asked_of = (
        lambda: LINKS.run(agents, ShowLinks(hidden)),
        lambda: SIMILAR.run(agents, FindSimilar(hidden)),
        lambda: MENTIONS.run(agents, FindMentions(hidden)),
    )
    for each in asked_of:
        with pytest.raises(NotFoundError):
            each()


KEPT_WORDS = ("zephyrine", "Zebracorn", "quokkamint", "Layoffs")


@dataclasses.dataclass(frozen=True, slots=True)
class Board:
    held: tuple[ServedJob, ...] = (
        ServedJob(1, "index", running=True, seconds=1.5, watched=False, collection="zephyrine", done=1),
        ServedJob(2, "embed", running=False, seconds=0.5, watched=True, collection="open"),
    )
    stops: list[int] = dataclasses.field(default_factory=list[int])

    def listed(self) -> tuple[ServedJob, ...]:
        return self.held

    def stopped(self, number: int) -> ServedJob:
        found = [job for job in self.held if job.id == number]
        if not found:
            raise no_job(number)
        self.stops.append(number)
        return found[0]


@pytest.fixture
def kept(tmp_path: Path) -> Acting:
    home = tmp_path / "home"
    collection(tmp_path, home, "open", {"Plan.md": "Note: the plan of Kestrel names [[Budget]].\n"})
    write(
        tmp_path / "zephyrine" / "Zebracorn.md", "Note: Kestrel, the quokkamint project behind the Plan: [[Layoffs]].\n"
    )
    add(home, AddCollection(str(tmp_path / "zephyrine"), agents=False))
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())
    jobs = Board()
    board = partial(HomeBoard, jobs=jobs.held)
    return Acting(
        Settings(home=home, user=None, cwd=tmp_path), quiet, float, Hashed, Audience.AGENTS, jobs=jobs, board=board
    )


READS: dict[str, tuple[Callable[[Acting], object], bool]] = {
    "browse": (lambda acting: BROWSE.run(acting, BrowseFolder("open")), False),
    "candidates": (lambda acting: CANDIDATES.run(acting, FindCandidates("Kestrel")), True),
    "get": (lambda acting: GET.run(acting, GetDocuments((WantedDocument("open/Plan.md"),))), False),
    "jobs": (lambda acting: JOBS.run(acting, ListJobs()), True),
    "links": (lambda acting: LINKS.run(acting, ShowLinks("open/Plan.md")), False),
    "mentions": (lambda acting: MENTIONS.run(acting, FindMentions("open/Plan.md")), True),
    "query": (lambda acting: QUERY.run(acting, SearchHybrid("Kestrel")), True),
    "search": (lambda acting: SEARCH.run(acting, SearchKeywords("Kestrel")), True),
    "shared": (lambda acting: LIST_SHARED.run(acting, ListShared()), True),
    "similar": (lambda acting: SIMILAR.run(acting, FindSimilar("open/Plan.md")), True),
    "status": (lambda acting: STATUS.run(acting, ShowStatus()), True),
    "top": (lambda acting: BOARD.run(acting, ShowBoard()), True),
    "unresolved": (lambda acting: UNRESOLVED.run(acting, ListUnresolved()), True),
    "vsearch": (lambda acting: VSEARCH.run(acting, SearchVectors("Kestrel")), True),
}


def _kept_words(answer: object) -> list[str]:
    said = json.dumps(encoded(answer))
    return [word for word in KEPT_WORDS if word in said]


def test_every_act_that_writes_nothing_is_tried_on_what_agents_may_not_see() -> None:
    assert sorted(READS) == sorted(act.name for act in ACTS if not act.writes)


@pytest.mark.parametrize("name", sorted(READS))
def test_no_answer_to_an_agent_holds_a_word_of_a_collection_kept_from_agents(kept: Acting, name: str) -> None:
    run, people_see_it = READS[name]
    assert bool(_kept_words(run(dataclasses.replace(kept, audience=Audience.PEOPLE)))) is people_see_it
    assert _kept_words(run(kept)) == []


def test_an_agent_is_told_the_collection_of_a_job_only_where_it_may_see_it(kept: Acting) -> None:
    listed = (JOBS.run(kept, ListJobs()), JOBS.run(dataclasses.replace(kept, audience=Audience.PEOPLE), ListJobs()))
    assert [[job.collection for job in each.jobs] for each in listed] == [[None, "open"], ["zephyrine", "open"]]


def test_an_agent_is_told_how_far_a_job_got_only_where_it_may_see_its_collection(kept: Acting) -> None:
    board = Board((*Board().held, ServedJob(3, "reindex", running=True, seconds=0.5, watched=False, done=2)))
    agents, people = (
        dataclasses.replace(kept, jobs=board, audience=each) for each in (Audience.AGENTS, Audience.PEOPLE)
    )
    listed = (JOBS.run(agents, ListJobs()), JOBS.run(people, ListJobs()))
    assert [[job.done for job in each.jobs] for each in listed] == [[None, None, 2], [1, None, 2]]


def test_an_agent_may_stop_only_a_job_of_a_collection_it_may_see(kept: Acting) -> None:
    with pytest.raises(NotFoundError) as hidden:
        JOBS.run(kept, ListJobs(stop=1))
    with pytest.raises(NotFoundError) as unknown:
        JOBS.run(kept, ListJobs(stop=3))
    people = dataclasses.replace(kept, audience=Audience.PEOPLE)
    stopped = (JOBS.run(kept, ListJobs(stop=2)).stopped, JOBS.run(people, ListJobs(stop=1)).stopped)
    assert (hidden.value.message, unknown.value.message) == ("there is no job 1", "there is no job 3")
    assert hidden.value.remedy == unknown.value.remedy
    assert (stopped, cast("Board", kept.jobs).stops) == ((2, 1), [2, 1])


NAMING_KEPT: dict[str, Callable[[Acting], object]] = {
    "browse": lambda acting: BROWSE.run(acting, BrowseFolder("zephyrine")),
    "unresolved": lambda acting: UNRESOLVED.run(acting, ListUnresolved(("zephyrine",))),
}


@pytest.mark.parametrize("name", sorted(NAMING_KEPT))
def test_a_collection_kept_from_agents_that_an_agent_names_is_unknown(kept: Acting, name: str) -> None:
    with pytest.raises(NotFoundError):
        NAMING_KEPT[name](kept)


def test_an_agent_reindexes_files_it_may_see_and_their_passages_are_embedded(agents: Acting, tmp_path: Path) -> None:
    write(tmp_path / "open" / "Plan.md", "Note: the plan of Osprey.\n")
    done = REINDEX.run(agents, ReindexFiles(("open/Plan.md",)))
    assert [(one.name, [(each.id, each.state) for each in one.named]) for one in done.indexed.collections] == [
        ("open", [("open/Plan.md", "changed")])
    ]
    assert done.embedded == EmbedResult((CollectionEmbedded("open", Embedded(1, 0)),))
    assert _hits(VSEARCH.run(agents, SearchVectors("Osprey", k=1))) == ["open/Plan.md"]
    with pytest.raises(InvalidRequestError):
        REINDEX.run(agents, ReindexFiles((str(tmp_path / "hidden" / "Secret.md"),)))


def test_files_of_a_collection_never_embedded_are_indexed_alone(tmp_path: Path) -> None:
    home = tmp_path / "home"
    collection(tmp_path, home, "plain", {"a.md": "Note: alpha.\n"})
    indexed(home)
    acting = Acting(Settings(home=home, user=None, cwd=tmp_path), quiet, float, Hashed, Audience.AGENTS)
    done = REINDEX.run(acting, ReindexFiles(("plain/a.md",)))
    assert (len(done.indexed.collections), done.embedded) == (1, None)


def test_files_reindexed_while_the_worker_cannot_be_reached_are_indexed_and_the_embedding_said_to_fail(
    agents: Acting, tmp_path: Path
) -> None:
    unreachable = Remote(MachineAddress(LOOPBACK, nobody_listens(), "t", "p"), VERSION)
    write(tmp_path / "open" / "Plan.md", "Note: the plan of Osprey.\n")
    with pytest.raises(ModelUnavailableError, match="is unreachable or failed"):
        REINDEX.run(dataclasses.replace(agents, models=lambda: unreachable), ReindexFiles(("open/Plan.md",)))
    assert _hits(SEARCH.run(agents, SearchKeywords("Osprey"))) == ["open/Plan.md"]


def test_files_reindexed_in_a_collection_never_embedded_never_ask_the_models(tmp_path: Path) -> None:
    home = tmp_path / "home"
    collection(tmp_path, home, "plain", {"a.md": "Note: alpha.\n"})
    indexed(home)
    unreachable = Remote(MachineAddress(LOOPBACK, nobody_listens(), "t", "p"), VERSION)
    settings = Settings(home=home, user=None, cwd=tmp_path)
    acting = Acting(settings, quiet, float, lambda: unreachable, Audience.AGENTS)
    assert REINDEX.run(acting, ReindexFiles(("plain/a.md",))).embedded is None


def test_the_models_are_this_machine_s_unless_a_worker_is_named(tmp_path: Path) -> None:
    here = Settings(home=tmp_path, user=None, cwd=tmp_path)
    there = dataclasses.replace(here, worker=MachineAddress("workstation", 8766, "t", "p"))
    local, remote = fresh_models(here), fresh_models(there)
    assert isinstance(local, Deferred)
    assert isinstance(remote, Remote)
    assert ((local.model, local.reranker), remote.worker) == ((here.embed_model, here.rerank_model), there.worker)


def test_scans_are_read_here_unless_a_worker_is_named(tmp_path: Path) -> None:
    here = Settings(home=tmp_path, user=None, cwd=tmp_path, gpus="1")
    there = dataclasses.replace(here, worker=MachineAddress("workstation", 8766, "t", "p"))
    local, elsewhere = (
        readers_of(Acting(each, quiet, float, Hashed, Audience.PEOPLE)).scanning for each in (here, there)
    )
    assert (local.setting, local.gpus, local.worker) == (here.ocr, "1", None)
    assert elsewhere.worker is not None
    reader = elsewhere.worker()
    assert isinstance(reader, RemoteOcr)
    assert reader.worker == there.worker
    reader.close()


SEARCH_ACTS: dict[str, Callable[[Acting], SearchResult]] = {
    "search": lambda acting: SEARCH.run(acting, SearchKeywords("kestrel", k=MANY)),
    "vsearch": lambda acting: VSEARCH.run(acting, SearchVectors("kestrel", k=MANY)),
    "query": lambda acting: QUERY.run(acting, SearchHybrid("kestrel", k=MANY)),
}


@pytest.mark.parametrize("name", sorted(SEARCH_ACTS))
def test_a_search_act_reads_ahead_on_the_readers_its_acting_allows(tmp_path: Path, name: str) -> None:
    home, allowance = home_of(tmp_path, KESTRELS, embedded=Hashed()), Counted()
    acting = Acting(Settings(home=home, user=None, cwd=tmp_path), quiet, float, Hashed, Audience.AGENTS)
    found = SEARCH_ACTS[name](dataclasses.replace(acting, readers_ahead=allowance))
    assert (len(found.hits), allowance.asked, allowance.out) == (MANY, [MOST_READERS_A_STORE], 0)


@pytest.mark.parametrize("audience, asked", [(Audience.PEOPLE, [Audience.PEOPLE]), (Audience.AGENTS, [])])
def test_the_status_an_agent_reads_waits_on_no_other_machine_as_it_shows_none(
    tmp_path: Path, audience: Audience, asked: list[Audience]
) -> None:
    home = tmp_path / "home"
    connect(home, ConnectMachine("laptop", "https://t0ken.p1n@laptop:8767"), Away())
    listing = Away()
    acting = Acting(Settings(home=home, user=None, cwd=tmp_path), quiet, float, Hashed, audience, machines=listing)
    shown = STATUS.run(acting, ShowStatus())
    assert (len(shown.machines), listing.listed_for) == (len(asked), asked)
