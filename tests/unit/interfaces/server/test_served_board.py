import dataclasses
import sys
import threading
from pathlib import Path
from typing import TYPE_CHECKING

import pytest

from sift.api.board import HomeBoard, QueryState
from sift.api.collections import AddCollection
from sift.api.serving import ServeHome
from sift.api.wire import CONTRACT, CONTRACT_HEADER, contract_text
from sift.app.collections import add
from sift.interfaces.server.endpoint import ThisSift
from sift.interfaces.server.keys import worker_key
from sift.interfaces.server.serving import SERVE, held
from sift.settings import Settings
from sift.storage.connections import keep_connection
from tests.files import write
from tests.homes import indexed
from tests.serving import VERSION, asked, running
from tests.unit.interfaces.server.test_agents import result
from tests.waits import joined, paused, until
from tests.workers import LOOPBACK, Canning, canned

if TYPE_CHECKING:
    from sift.api.events import Event

SPOKEN = {CONTRACT_HEADER: contract_text(CONTRACT)}
FOUND = b'{"answer": {"found": [], "model": null, "searched": 1}}\n'
SEARCHED = {"query": "robot"}


@pytest.fixture
def home(settings: Settings, tmp_path: Path) -> Settings:
    write(tmp_path / "notes" / "robots.md", "# Robots\n\nA robot vacuum broke.\n")
    add(settings.home, AddCollection(str(tmp_path / "notes")))
    indexed(settings.home)
    return settings


def _states(board: HomeBoard) -> list[QueryState]:
    return [each.state for each in board.queries]


def test_searches_from_people_and_agents_are_counted_and_other_commands_are_not(home: Settings) -> None:
    with running(home) as server:
        asked(server, "search", SEARCHED)
        result(server, "tools/call", {"name": "search", "arguments": SEARCHED})
        asked(server, "search", {"query": "robot", "collections": ["nowhere"]})
        asked(server, "status", {})
        board = server.serving.board.queried()
    assert (board.answered, board.failed, _states(board)) == (2, 1, [QueryState.FAILED])


def test_a_search_waiting_on_another_machine_is_shown_waiting_on_it(home: Settings, tmp_path: Path) -> None:
    waiting, key = threading.Event(), worker_key(tmp_path / "laptop")
    answers = {"/api/candidates": (200, FOUND), "/api/ping": (204, b"")}
    with canned(key, answers, SPOKEN, Canning(held={"/api/candidates": waiting})) as machine:
        keep_connection(home.home, "laptop", f"https://{key.key}@{LOOPBACK}:{machine.port}")
        with running(home) as server:
            searching = threading.Thread(target=asked, args=(server, "search", SEARCHED))
            searching.start()
            try:
                shown = until(lambda: _states(server.serving.board.queried()) == [QueryState.ASKING])
            finally:
                waiting.set()
                joined(searching)
            board = server.serving.board.queried()
    assert (shown, board.answered, board.queries) == (True, 1, ())


@pytest.mark.parametrize("plain", [False, True])
def test_a_home_reports_its_board_as_it_changes_unless_asked_to_stay_plain(settings: Settings, *, plain: bool) -> None:
    heard: list[Event] = []
    asking = ServeHome(port=0, plain=plain)
    this = ThisSift(lambda: VERSION, sys.platform)
    with held(settings, asking, this, heard.append, dataclasses.replace(SERVE, show_every=0.01)):
        if plain:
            paused(0.3)
        else:
            assert until(lambda: any(isinstance(each, HomeBoard) for each in heard))
    boards = [each for each in heard if isinstance(each, HomeBoard)]
    assert (len(boards), boards[:1]) == ((0, []) if plain else (1, [HomeBoard()]))
