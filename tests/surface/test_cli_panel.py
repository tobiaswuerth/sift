import dataclasses
import io
import re
import signal
import sys
import threading
from collections.abc import Callable
from functools import partial
from pathlib import Path

import pytest

from sift.api.serving import MachineAddress
from sift.interfaces.cli.main import run
from sift.interfaces.server.keys import worker_key
from sift.remote.pings import WORKER_PING, pinged
from sift.remote.pulses import Pulses
from sift.settings import Settings
from tests.surface.commands import Terminal
from tests.surface.test_serve_cli import answers
from tests.tiny_model import tiny_model, tiny_reranker
from tests.waits import until

BOARD_THREAD = "sift-board"
LENT_AT = re.compile(r"https://127\.0\.0\.1:(\d+)")
SERVING = {
    "serve": ("serve", "--port", "0"),
    "ui": ("ui", "--no-browser"),
    "worker": ("worker", "--port", "0", "--host", "127.0.0.1"),
}


def _lent_answers(settings: Settings, said: Callable[[], str]) -> bool:
    lent = LENT_AT.search(said())
    if lent is None:
        return False
    key = worker_key(settings.home)
    address, pulses = MachineAddress("127.0.0.1", int(lent.group(1)), key.token, key.pin), Pulses()
    pinged(pulses, address, WORKER_PING)
    return pulses.of(address.address).round_trip is not None


def _boarded_once_answering(answering: Callable[[], bool], seen: list[bool]) -> None:
    try:
        if until(answering):
            seen.append(any(each.name == BOARD_THREAD for each in threading.enumerate()))
    finally:
        signal.raise_signal(signal.SIGINT)


def _answering(name: str, settings: Settings, said: Callable[[], str]) -> Callable[[], bool]:
    return partial(_lent_answers, settings, said) if name == "worker" else partial(answers, settings)


def _served(settings: Settings, name: str) -> Settings:
    if name != "worker":
        return settings
    models = settings.home.parent / "models"
    return dataclasses.replace(settings, embed_model=str(tiny_model(models)), rerank_model=str(tiny_reranker(models)))


@pytest.mark.parametrize("name", sorted(SERVING))
def test_redirected_a_serving_command_builds_no_panel(settings: Settings, name: str) -> None:
    err, seen, served = io.StringIO(), list[bool](), _served(settings, name)
    answering = _answering(name, served, err.getvalue)
    threading.Thread(target=_boarded_once_answering, args=(answering, seen), daemon=True).start()
    code = run(SERVING[name], served, io.StringIO(), err)
    assert (code, seen) == (0, [False])


@pytest.mark.parametrize("name", sorted(SERVING))
def test_in_a_terminal_a_serving_command_builds_its_panel_where_it_can_draw_it(
    settings: Settings, tmp_path: Path, name: str
) -> None:
    drawn_in_place = sys.platform != "win32"
    written = tmp_path / "err"
    seen, served = list[bool](), _served(settings, name)
    answering = _answering(name, served, lambda: written.read_bytes().decode())
    with Terminal(written.open("w+b"), encoding="utf-8", newline="\n") as err:
        threading.Thread(target=_boarded_once_answering, args=(answering, seen), daemon=True).start()
        code = run(SERVING[name], served, io.StringIO(), err)
    assert (code, seen) == (0, [drawn_in_place])
