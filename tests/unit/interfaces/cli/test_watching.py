import argparse
import dataclasses
import io
import sys
from collections.abc import Callable
from functools import partial
from pathlib import Path

from sift.api.board import HomeBoard, WorkerBoard
from sift.api.events import Event
from sift.api.serving import MachineAddress
from sift.interfaces.cli.context import Context
from sift.interfaces.cli.entries import command_of
from sift.interfaces.cli.shown.outcome import Shown
from sift.interfaces.console.style import PLAIN
from sift.interfaces.server.serving import HomeServer
from sift.settings import Settings
from tests.models import Hashed
from tests.serving import VERSION, running
from tests.surface.commands import ran
from tests.workers import LOOPBACK, nobody_listens, working


class Interrupting:
    def __init__(self, after: int, between: Callable[[], object] = lambda: None) -> None:
        self.after: int = after
        self.between: Callable[[], object] = between
        self.seen: list[Event] = []

    def __call__(self, event: Event) -> None:
        self.seen.append(event)
        if len(self.seen) == 1:
            self.between()
        if len(self.seen) == self.after:
            raise KeyboardInterrupt

    def kinds(self) -> list[type]:
        return [type(each) for each in self.seen]


class Resting:
    def __init__(self, until: float) -> None:
        self.until: float = until
        self.now: float = 0.0

    def __call__(self, seconds: float) -> None:
        self.now += seconds
        if self.now >= self.until:
            raise KeyboardInterrupt


def unrested(_seconds: float) -> None:
    return None


def _watched(
    settings: Settings, server: HomeServer, told: Interrupting, rest: Callable[[float], None] = unrested
) -> Shown:
    context = Context(
        settings,
        sys.platform,
        json=False,
        style=PLAIN,
        report=told,
        browse=lambda _url: None,
        version=lambda: VERSION,
        stdio=lambda: (io.BytesIO(), io.BytesIO()),
        server=server.endpoint,
        drawn_in_place=True,
        rest=rest,
    )
    return command_of("top").run(argparse.Namespace(), context)


def test_drawn_in_place_top_reports_the_home_and_its_worker_until_ctrl_c(settings: Settings, tmp_path: Path) -> None:
    lent_settings = Settings(tmp_path / "worker", None, tmp_path, state=tmp_path / "worker-state")
    with working(lent_settings, Hashed()) as worker:
        served = dataclasses.replace(settings, worker=worker.address)
        told = Interrupting(after=3, between=partial(ran, served, "search", "robot"))
        with running(served) as server:
            shown = _watched(served, server, told)
    assert (shown, told.kinds(), told.seen[2] != told.seen[0]) == (
        Shown((), ()),
        [HomeBoard, WorkerBoard, HomeBoard],
        True,
    )


def test_drawn_in_place_top_leaves_out_a_worker_that_does_not_answer(settings: Settings) -> None:
    gone = dataclasses.replace(settings, worker=MachineAddress(LOOPBACK, nobody_listens(), "t0ken", "p1n"))
    told = Interrupting(after=2)
    with running(gone) as server:
        shown = _watched(gone, server, told)
    assert (shown, told.kinds()) == (Shown((), ()), [HomeBoard, HomeBoard])


def test_drawn_in_place_top_shows_the_home_twice_a_second(settings: Settings) -> None:
    told = Interrupting(after=100)
    with running(settings) as server:
        _watched(settings, server, told, Resting(until=5.0))
    assert told.kinds() == [HomeBoard] * 10
