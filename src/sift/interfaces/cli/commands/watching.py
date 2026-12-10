import argparse
from collections.abc import Mapping
from types import MappingProxyType
from typing import TYPE_CHECKING, Protocol

from sift.api.board import HomeBoard, WorkerBoard
from sift.api.errors import SiftError
from sift.interfaces.acts.watching import BOARD
from sift.interfaces.cli.commands.making import answered, as_json
from sift.interfaces.cli.context import Command, Context
from sift.interfaces.cli.shown.outcome import Shown
from sift.interfaces.console.panel import home_lines, worker_lines
from sift.late import late
from sift.settings import Settings

if TYPE_CHECKING:
    from sift.api.serving import MachineAddress

REMOTE = "sift.inference.remote"
TOP_EVERY_SECONDS = 0.5
WIDEST = 1000


class WorkerBoards(Protocol):
    def worker_board(self, worker: "MachineAddress") -> WorkerBoard: ...


def _worker(settings: Settings) -> WorkerBoard | None:
    if settings.worker is None:
        return None
    try:
        return late(REMOTE, WorkerBoards).worker_board(settings.worker)
    except SiftError:
        return None


def _once(home: HomeBoard, worker: WorkerBoard | None, context: Context) -> Shown:
    lines = home_lines(home, WIDEST, context.style)
    return Shown((*lines, *(() if worker is None else worker_lines(worker, WIDEST, context.style))), ())


def _top_run(namespace: argparse.Namespace, context: Context) -> Shown:
    home = answered(BOARD, namespace, context, None)
    if context.json:
        return Shown((as_json(home),), ())
    if not context.drawn_in_place:
        return _once(home, _worker(context.settings), context)
    try:
        while True:
            context.report(home)
            worker = _worker(context.settings)
            if worker is not None:
                context.report(worker)
            context.rest(TOP_EVERY_SECONDS)
            home = answered(BOARD, namespace, context, None)
    except KeyboardInterrupt:
        return Shown((), ())


COMMANDS: Mapping[str, Command] = MappingProxyType({"top": Command(_top_run)})


if TYPE_CHECKING:
    from sift.inference import remote as _remote

    _REMOTE: WorkerBoards = _remote
