import dataclasses
import json
from collections.abc import Generator
from functools import partial
from pathlib import Path
from typing import TYPE_CHECKING, cast

import pytest

from sift.api.board import ClientShown, WorkerBoard, WorkShown
from sift.api.serving import ServeWorker
from sift.interfaces.server.board import HOUR_MINUTES
from sift.interfaces.worker.board import HOUR_SECONDS, WorkBoard
from sift.interfaces.worker.serving import lent
from sift.settings import Settings
from tests.models import Hashed
from tests.serving import VERSION
from tests.waits import paused, until
from tests.workers import LOOPBACK, QUICK, FakePages, LiveWorker, asked, offered, working

if TYPE_CHECKING:
    from sift.api.events import Event

TEXTS = {"texts": ["brush strokes"], "query": True}


class Clock:
    def __init__(self) -> None:
        self.now: float = 0.0

    def __call__(self) -> float:
        return self.now


def test_work_is_shown_waiting_then_running_then_counted_as_done_or_failed() -> None:
    board = WorkBoard(Clock())
    first, second = board.asked("embed", "192.0.2.7"), board.asked("rerank", "192.0.2.9")
    waiting = board.shown("an/embedder").work
    seen = board.running(first, lambda: board.shown("an/embedder").work)
    board.ended(first, done=True)
    board.ended(second, done=False)
    embed, rerank = (
        partial(WorkShown, "embed", asked_by="192.0.2.7"),
        partial(WorkShown, "rerank", asked_by="192.0.2.9"),
    )
    assert waiting == (embed(running=False), rerank(running=False))
    assert seen == (embed(running=True), rerank(running=False))
    assert board.shown("an/embedder") == WorkerBoard("an/embedder", resting=False, done=1, failed=1)


def test_the_machines_a_worker_heard_from_are_shown_with_when_and_forgotten_after_an_hour() -> None:
    clock = Clock()
    board = WorkBoard(clock)
    board.heard("192.0.2.7")
    clock.now = 100.0
    board.heard("192.0.2.9")
    clock.now = 103.4
    shown = board.shown("m").clients
    clock.now = 3700.5
    assert shown == (ClientShown("192.0.2.9", 3.0), ClientShown("192.0.2.7", 103.0))
    assert board.shown("m").clients == ()


def test_what_a_worker_keeps_of_its_clients_and_counts_stays_bounded_while_nobody_reads_it() -> None:
    clock = Clock()
    board = WorkBoard(clock)
    for at in range(0, 20 * 3600, 7):
        clock.now = float(at)
        board.heard(f"192.0.{at // 256}.{at % 256}")
        board.ended(board.asked("embed", "192.0.2.7"), done=True)
    assert (len(board.clients), len(board.hourly.minutes)) == (515, HOUR_MINUTES)
    clock.now += HOUR_SECONDS
    assert len(board.shown("m").clients) == 1
    clock.now += 1.0
    assert board.shown("m").clients == ()


def test_models_let_go_when_idle_are_shown_resting_until_work_wakes_them() -> None:
    board = WorkBoard(Clock())
    kept = board.rested(lambda: False)()
    resting = board.rested(lambda: True)()
    shown = board.shown("m").resting
    board.running(board.asked("embed", "192.0.2.7"), lambda: None)
    assert (kept, resting, shown, board.shown("m").resting) == (False, True, True, False)


@pytest.fixture
def worker(settings: Settings) -> Generator[LiveWorker]:
    with working(settings, Hashed(), how=dataclasses.replace(QUICK, show_every=0.01)) as live:
        yield live


def test_a_worker_answers_its_board_with_its_key_alone_and_reports_it_as_it_changes(worker: LiveWorker) -> None:
    assert asked(worker, "POST", "/embed", TEXTS)[0] == 200
    status, said = asked(worker, "GET", "/board")
    board = cast("dict[str, list[dict[str, object]]]", json.loads(said))
    assert (status, board["model"], board["done"], [each["address"] for each in board["clients"]]) == (
        200,
        "hashed-words",
        1,
        [LOOPBACK],
    )
    assert asked(worker, "GET", "/board", authorization="Bearer wrong")[0] == 401
    assert until(lambda: any(isinstance(each, WorkerBoard) and each.done == 1 for each in worker.heard))


def test_a_worker_asked_to_stay_plain_reports_no_board(settings: Settings, tmp_path: Path) -> None:
    heard: list[Event] = []
    asking = ServeWorker(port=0, host=LOOPBACK, plain=True)
    how = dataclasses.replace(QUICK, models=offered(Hashed()), ocr=offered(FakePages()), show_every=0.01)
    with lent(dataclasses.replace(settings, cwd=tmp_path), asking, VERSION, heard.append, how):
        paused(0.3)
    assert not [each for each in heard if isinstance(each, WorkerBoard)]
