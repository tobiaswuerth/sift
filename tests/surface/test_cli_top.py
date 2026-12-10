import dataclasses
import io
import json
import sys
import threading
from pathlib import Path
from typing import cast

import pytest

from sift.interfaces.cli.main import run
from sift.interfaces.server.keys import worker_key
from sift.settings import Settings
from tests.models import Hashed
from tests.serving import running
from tests.surface.commands import Terminal, ran
from tests.waits import joined, until
from tests.workers import canned, working

IDLE = " queries  none in flight · 0 answered · 0 failed in the last hour"


def test_top_without_a_home_process_says_there_is_nothing_to_watch(settings: Settings) -> None:
    code, out, err = ran(settings, "top")
    assert (code, out) == (1, "")
    assert err.startswith("error  there is nothing to watch: no home process runs")


def test_top_in_json_prints_the_board_of_the_home_process(settings: Settings) -> None:
    with running(settings):
        code, out, _ = ran(settings, "--json", "top")
    board = cast("dict[str, object]", json.loads(out))
    assert (code, board["queries"], board["answered"], board["machines"], board["worker"]) == (0, [], 0, [], None)


def test_top_outside_a_terminal_prints_the_home_and_its_worker_once(settings: Settings, tmp_path: Path) -> None:
    lent_settings = Settings(tmp_path / "worker", None, tmp_path, state=tmp_path / "worker-state")
    with working(lent_settings, Hashed()) as worker:
        served = dataclasses.replace(settings, worker=worker.address)
        with running(served):
            code, out, _ = ran(served, "top")
    lines = out.splitlines()
    assert (code, lines[0], "  worker  hashed-words · ready" in lines) == (0, IDLE, True)
    assert any(line.startswith(f"  worker  {worker.address.host} ") for line in lines)


def test_top_in_a_terminal_draws_the_board_in_place_until_the_home_process_stops(
    settings: Settings, tmp_path: Path
) -> None:
    drawn_in_place = sys.platform != "win32"
    out = io.StringIO()
    with Terminal((tmp_path / "err").open("w+b"), encoding="utf-8", newline="\n") as err:
        codes: list[int] = []
        with running(settings):
            watching = threading.Thread(target=lambda: codes.append(run(["top"], settings, out, err)))
            watching.start()
            drawn = until(lambda: IDLE in (out.getvalue() + (tmp_path / "err").read_bytes().decode()))
        joined(watching)
        err.flush()
        said = (tmp_path / "err").read_bytes().decode()
    assert drawn is True
    if drawn_in_place:
        assert (codes, f"\x1b[J{IDLE}" in said, out.getvalue()) == ([1], True, "")
    else:
        assert (codes, out.getvalue().splitlines()[0]) == ([0], IDLE)


@pytest.mark.parametrize("answer", [(200, b"not a board"), (404, b'{"detail": "Not Found"}')])
def test_top_leaves_out_a_worker_that_answers_no_board(
    settings: Settings, tmp_path: Path, answer: tuple[int, bytes]
) -> None:
    with canned(worker_key(tmp_path / "worker"), {"/": (200, b"{}"), "/board": answer}) as address:
        served = dataclasses.replace(settings, worker=address)
        with running(served):
            code, out, _ = ran(served, "top")
    lines = out.splitlines()
    assert (code, lines[0], [line for line in lines if line.startswith(("    work  ", " clients  "))]) == (0, IDLE, [])
