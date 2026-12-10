import dataclasses
import io
import signal
import sys
import threading
from collections.abc import Callable
from pathlib import Path

import pytest

from sift.interfaces.cli.main import run
from sift.settings import Settings
from tests.surface.commands import Terminal
from tests.tiny_model import tiny_model, tiny_reranker
from tests.waits import until

BOARD_THREAD = "sift-board"
UP = "://127.0.0.1:"
SERVING = {
    "serve": ("serve", "--port", "0"),
    "ui": ("ui", "--no-browser"),
    "worker": ("worker", "--port", "0", "--host", "127.0.0.1"),
}


def _boarded_once_up(said: Callable[[], str], seen: list[bool]) -> None:
    try:
        if until(lambda: UP in said()):
            seen.append(any(each.name == BOARD_THREAD for each in threading.enumerate()))
    finally:
        signal.raise_signal(signal.SIGINT)


def _served(settings: Settings, name: str) -> Settings:
    if name != "worker":
        return settings
    models = settings.home.parent / "models"
    return dataclasses.replace(settings, embed_model=str(tiny_model(models)), rerank_model=str(tiny_reranker(models)))


@pytest.mark.parametrize("name", sorted(SERVING))
def test_redirected_a_serving_command_builds_no_panel(settings: Settings, name: str) -> None:
    err, seen = io.StringIO(), list[bool]()
    threading.Thread(target=_boarded_once_up, args=(err.getvalue, seen), daemon=True).start()
    code = run(SERVING[name], _served(settings, name), io.StringIO(), err)
    assert (code, seen) == (0, [False])


@pytest.mark.parametrize("name", sorted(SERVING))
def test_in_a_terminal_a_serving_command_builds_its_panel_where_it_can_draw_it(
    settings: Settings, tmp_path: Path, name: str
) -> None:
    drawn_in_place = sys.platform != "win32"
    written = tmp_path / "err"
    seen = list[bool]()
    with Terminal(written.open("w+b"), encoding="utf-8", newline="\n") as err:
        threading.Thread(
            target=_boarded_once_up, args=(lambda: written.read_bytes().decode(), seen), daemon=True
        ).start()
        code = run(SERVING[name], _served(settings, name), io.StringIO(), err)
    assert (code, seen) == (0, [drawn_in_place])
