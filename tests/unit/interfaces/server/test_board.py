import logging
import threading
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import override

import numpy as np
import pytest

from sift.api.board import HomeBoard, PeerShown, QueryShown, QueryState
from sift.api.collections import Audience, SharedCollection
from sift.api.documents import Documents, GetDocuments, WantedDocument
from sift.api.errors import StoreUnavailableError
from sift.api.events import Event
from sift.api.links import FindMentions, FindSimilar, Links, ShowLinks
from sift.api.search import SearchResult
from sift.api.serving import MachineAddress
from sift.api.sharing import CandidatesFound, FindCandidates, NamedMachine
from sift.app.sharing import Machines
from sift.domain.codec.codes import Floats, Halves
from sift.inference.prepared import ModelsPrepared
from sift.interfaces.acts.acting import NO_JOBS, Acting
from sift.interfaces.server.board import FAILED_SHOWN_SECONDS, HOUR_MINUTES, UNSHOWN, Board, Watched, shown_until
from sift.interfaces.server.bodies import LOGGER
from sift.interfaces.server.staging import staged
from sift.remote.pulses import Pulses
from sift.settings import Settings
from sift.storage.connections import keep_connection
from tests.homes import quiet
from tests.waits import joined

KEY = "t0ken.p1n"
SETTINGS = Settings(Path("home"), None, Path())

PEOPLE, AGENTS = Audience.PEOPLE, Audience.AGENTS


class Clock:
    def __init__(self) -> None:
        self.now: float = 0.0

    def __call__(self) -> float:
        return self.now


def _states(board: Board) -> list[QueryState]:
    return [each.state for each in board.queried().queries]


def test_a_query_is_shown_queued_then_searching_then_by_what_it_waits_on_then_counted() -> None:
    board = Board(Clock())
    number = board.asked("search", PEOPLE)
    seen = [_states(board)]
    board.began(number)
    seen.append(_states(board))
    with board.staged(number, QueryState.ASKING):
        seen.append(_states(board))
    with board.staged(number, QueryState.MODEL):
        seen.append(_states(board))
    board.ended(number, answered=True)
    assert seen == [[QueryState.QUEUED], [QueryState.SEARCHING], [QueryState.ASKING], [QueryState.MODEL]]
    assert board.queried() == HomeBoard(answered=1)


def test_a_query_waiting_on_machines_in_parallel_waits_until_the_last_answers() -> None:
    board = Board(Clock())
    number = board.asked("query", AGENTS)
    board.began(number)
    with board.staged(number, QueryState.ASKING):
        with board.staged(number, QueryState.ASKING):
            pass
        assert _states(board) == [QueryState.ASKING]
    assert board.queried().queries == (QueryShown("query", QueryState.SEARCHING, AGENTS),)


def test_a_failed_query_is_shown_failed_for_a_few_seconds_and_counted_for_an_hour() -> None:
    clock = Clock()
    board = Board(clock)
    number = board.asked("get", PEOPLE)
    board.began(number)
    board.ended(number, answered=False)
    shown = board.queried()
    clock.now = FAILED_SHOWN_SECONDS + 0.1
    later = board.queried()
    clock.now = 3600.0
    assert (shown.queries, shown.failed) == ((QueryShown("get", QueryState.FAILED, PEOPLE),), 1)
    assert (later.queries, later.failed) == ((), 1)
    assert board.queried().failed == 0


def test_queries_are_counted_over_the_last_hour_by_the_minute() -> None:
    clock = Clock()
    board = Board(clock)
    for at in (10.0, 1000.0, 3590.0):
        clock.now = at
        number = board.asked("search", PEOPLE)
        board.began(number)
        board.ended(number, answered=True)
    clock.now = 3599.0
    first = board.queried().answered
    clock.now = 3600.0
    assert (first, board.queried().answered) == (3, 2)


def test_what_a_board_keeps_of_failed_and_counted_queries_stays_bounded_while_nobody_reads_it() -> None:
    clock = Clock()
    board = Board(clock)
    for at in range(0, 20 * 3600, 7):
        clock.now = float(at)
        number = board.asked("get", PEOPLE)
        board.ended(number, answered=False)
    assert (len(board.failures), len(board.hourly.minutes)) == (1, HOUR_MINUTES)
    clock.now += FAILED_SHOWN_SECONDS
    assert len(board.queried().queries) == 1
    clock.now += 1.0
    assert board.queried().queries == ()


def test_what_is_no_query_is_neither_shown_nor_counted() -> None:
    board = Board(Clock())
    number = board.asked("status", PEOPLE)
    board.began(number)
    with board.staged(number, QueryState.ASKING):
        assert board.queried() == HomeBoard()
    board.ended(number, answered=False)
    assert board.queried() == HomeBoard()


def test_queries_asked_from_many_threads_at_once_all_end_and_count() -> None:
    board = Board(Clock())

    def asked_and_answered() -> None:
        for _ in range(200):
            number = board.asked("search", PEOPLE)
            board.began(number)
            with board.staged(number, QueryState.MODEL):
                pass
            board.ended(number, answered=True)

    threads = [threading.Thread(target=asked_and_answered) for _ in range(8)]
    for each in threads:
        each.start()
    for each in threads:
        joined(each)
    assert board.queried() == HomeBoard(answered=1600)


@dataclass
class Watching:
    board: Board
    seen: list[tuple[str, list[QueryState]]] = field(default_factory=list[tuple[str, list[QueryState]]])
    name: str = "a/model"

    def prepare(self) -> ModelsPrepared:
        return ModelsPrepared((), built=False)

    def prepare_many(self) -> ModelsPrepared:
        return ModelsPrepared(("many",), built=False)

    def prepare_ranker(self) -> ModelsPrepared:
        return ModelsPrepared(("ranker",), built=True)

    def encode(self, texts: Sequence[str], *, query: bool) -> Halves:
        self.seen.append((f"encoded for a query: {query}", _states(self.board)))
        return np.zeros((len(texts), 4), np.float16)

    def rerank(self, query: str, texts: Sequence[str]) -> Floats:
        self.seen.append((f"reranked for {query}", _states(self.board)))
        return np.zeros(len(texts), np.float32)


def test_the_models_a_query_uses_show_it_in_model_work_and_answer_as_the_models_do() -> None:
    board = Board(Clock())
    number = board.asked("query", PEOPLE)
    board.began(number)
    models = Watching(board)
    acting = staged(Acting(SETTINGS, quiet, Clock(), lambda: models, PEOPLE), board, number)
    used = acting.models()
    vectors, scores = used.encode(["robot"], query=True), used.rerank("robot", ["a robot"])
    asked = (used.name, used.prepare(), used.prepare_many(), used.prepare_ranker(), vectors.shape, scores.shape)
    told = (models.name, models.prepare(), models.prepare_many(), models.prepare_ranker(), (1, 4), (1,))
    assert (models.seen, asked, staged(acting, board, None) is acting) == (
        [("encoded for a query: True", [QueryState.MODEL]), ("reranked for robot", [QueryState.MODEL])],
        told,
        True,
    )


def test_a_snapshot_shows_each_connected_machine_and_the_worker_as_their_pings_found_them(tmp_path: Path) -> None:
    keep_connection(tmp_path, "laptop", f"https://{KEY}@192.0.2.7:8767")
    pulses = Pulses()
    pulses.answered("https://192.0.2.7:8767", round_trip=0.003, at=90.0)
    worker = MachineAddress("192.0.2.8", 8766, "t0ken", "p1n")
    pulses.missed(worker.address, "timed out")
    shown = Watched(Board(Clock()), pulses, tmp_path, worker, NO_JOBS, clock=lambda: 100.4).shown()
    laptop = PeerShown("laptop", "https://192.0.2.7:8767", round_trip=0.003, heard=10.0)
    assert (shown.machines, shown.worker) == ((laptop,), PeerShown("192.0.2.8", worker.address, 1, reason="timed out"))


def test_a_snapshot_that_fails_is_logged_once_and_the_reporting_goes_on(caplog: pytest.LogCaptureFixture) -> None:
    stop, heard, asked = threading.Event(), list[Event](), list[int]()

    def shown() -> HomeBoard:
        asked.append(len(asked))
        if len(asked) < 4:
            raise StoreUnavailableError("the catalog is busy", "wait")
        stop.set()
        return HomeBoard(answered=1)

    with caplog.at_level(logging.ERROR, LOGGER):
        shown_until(heard.append, shown, stop, 0.001)
    assert (heard, [record.getMessage() for record in caplog.records]) == ([HomeBoard(answered=1)], [UNSHOWN])


def test_a_snapshot_that_recursed_too_deep_ends_the_reporting() -> None:
    def shown() -> HomeBoard:
        raise RecursionError("maximum recursion depth exceeded")

    with pytest.raises(RecursionError):
        shown_until(quiet, shown, threading.Event(), 0.001)


@pytest.mark.parametrize("kind", ["search", "vsearch", "query", "mentions", "similar", "get", "candidates"])
def test_every_search_and_get_is_a_query(kind: str) -> None:
    board = Board(Clock())
    number = board.asked(kind, PEOPLE)
    assert board.queried().queries == (QueryShown(kind, QueryState.QUEUED, PEOPLE),)
    board.ended(number, answered=True)


LISTED = (SharedCollection("notes", 2, 5, 5, "a-model"),)
LAPTOP = NamedMachine("laptop", MachineAddress("192.0.2.7", 8767, "t0ken", "p1n"))


@dataclass
class Asked(Machines):
    board: Board
    seen: list[tuple[str, list[QueryState]]] = field(default_factory=list[tuple[str, list[QueryState]]])

    @override
    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]:
        self.seen.append(("listed", _states(self.board)))
        return LISTED

    @override
    def introduced(self, machine: NamedMachine) -> tuple[SharedCollection, ...]:
        self.seen.append(("introduced", _states(self.board)))
        return LISTED

    @override
    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        self.seen.append(("candidates", _states(self.board)))
        return CandidatesFound((), None, 1)

    @override
    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents:
        self.seen.append(("documents", _states(self.board)))
        return Documents((), ())

    @override
    def searched_from(
        self, machine: NamedMachine, request: FindSimilar | FindMentions, audience: Audience
    ) -> SearchResult:
        self.seen.append(("searched_from", _states(self.board)))
        return SearchResult((), 0, (), scored_by="vectors")

    @override
    def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links:
        self.seen.append(("links", _states(self.board)))
        return Links(request.id, "A", (), ())


def test_a_query_asking_another_machine_shows_it_waiting_and_listing_the_machine_does_not() -> None:
    board = Board(Clock())
    number = board.asked("get", PEOPLE)
    board.began(number)
    machines = Asked(board)
    acting = staged(Acting(SETTINGS, quiet, Clock(), lambda: Watching(board), PEOPLE, machines=machines), board, number)
    used = acting.machines
    answers = (
        used.listed(LAPTOP, PEOPLE),
        used.introduced(LAPTOP),
        used.candidates(LAPTOP, FindCandidates("robot"), PEOPLE),
        used.documents(LAPTOP, GetDocuments((WantedDocument("laptop:notes/a.md"),)), PEOPLE),
        used.searched_from(LAPTOP, FindSimilar("notes/a.md"), PEOPLE),
        used.links(LAPTOP, ShowLinks("notes/a.md"), PEOPLE),
    )
    searching, asking = [QueryState.SEARCHING], [QueryState.ASKING]
    assert (machines.seen, answers) == (
        [
            ("listed", searching),
            ("introduced", searching),
            ("candidates", asking),
            ("documents", asking),
            ("searched_from", asking),
            ("links", asking),
        ],
        (
            LISTED,
            LISTED,
            CandidatesFound((), None, 1),
            Documents((), ()),
            SearchResult((), 0, (), scored_by="vectors"),
            Links("notes/a.md", "A", (), ()),
        ),
    )
