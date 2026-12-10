import argparse
from collections.abc import Callable, Mapping
from dataclasses import replace
from importlib.metadata import version
from types import MappingProxyType
from typing import TYPE_CHECKING, BinaryIO, Protocol

from sift.api.errors import InvalidRequestError
from sift.api.events import Event, Listening, Reporter
from sift.api.package import PACKAGE
from sift.api.serving import PORT, OpenUi, Served, ServeHome, ServeWorker, UiOpened
from sift.interfaces.acts.acting import Acting
from sift.interfaces.cli.arguments import request_of
from sift.interfaces.cli.commands.making import acting, as_json
from sift.interfaces.cli.context import Command, Context
from sift.interfaces.cli.shown.outcome import Shown
from sift.interfaces.console.style import Style, Tone
from sift.interfaces.console.text import labelled, printable
from sift.interfaces.server.endpoint import IDLE_SECONDS, ThisSift, readable
from sift.interfaces.server.proxy import LOCALHOST, Pipes, Starting, proxied
from sift.interfaces.web.view import PREFIX
from sift.late import late
from sift.settings import Settings

SERVING = "sift.interfaces.server.serving"
WORKER = "sift.interfaces.worker.serving"


class HomeServes(Protocol):
    def serve(self, settings: Settings, request: ServeHome, this: ThisSift, report: Reporter) -> Served: ...


class ModelsLent(Protocol):
    def lend(self, settings: Settings, request: ServeWorker, version: str, report: Reporter) -> Served: ...


def _serve(
    acting: Acting, request: ServeHome, this: ThisSift, stdio: Callable[[], tuple[BinaryIO, BinaryIO]]
) -> Served:
    if request.stdio and request.port != PORT:
        said = "sift serve --stdio talks to the home process wherever it listens, so it takes no port"
        raise InvalidRequestError(said, "leave --port out, or start sift serve --port first", "port")
    if request.stdio:
        starting = Starting(idle=request.idle_exit or IDLE_SECONDS)
        proxied(acting.settings, this, acting.report, Pipes(*stdio()), starting)
        return Served("")
    return late(SERVING, HomeServes).serve(acting.settings, request, this, acting.report)


def _where_drawn[R: (ServeHome, ServeWorker)](request: R, context: Context) -> R:
    return request if context.drawn_in_place else replace(request, plain=True)


def _shown_served(served: Served, context: Context) -> Shown:
    return Shown((as_json(served),), ()) if context.json else _stopped(served, context.style)


def _serve_run(namespace: argparse.Namespace, context: Context) -> Shown:
    this = ThisSift(context.version, context.platform)
    request = _where_drawn(request_of(ServeHome, namespace), context)
    return _shown_served(_serve(acting(context), request, this, context.stdio), context)


def _lend_run(namespace: argparse.Namespace, context: Context) -> Shown:
    request = _where_drawn(request_of(ServeWorker, namespace), context)
    settings, report = context.settings, context.report
    return _shown_served(late(WORKER, ModelsLent).lend(settings, request, version(PACKAGE), report), context)


def opened_once_listening(report: Reporter, opening: Callable[[str], None]) -> Reporter:
    def said(event: Event) -> None:
        report(event)
        if isinstance(event, Listening):
            opening(f"{event.url}{PREFIX}")

    return said


def _unopened(_url: str) -> None:
    return None


def _ui(acting: Acting, request: OpenUi, browse: Callable[[str], None], this: ThisSift, *, plain: bool) -> UiOpened:
    opening = _unopened if request.no_browser else browse
    endpoint = readable(acting.settings, this.version, this.platform)
    if endpoint is not None:
        url = f"http://{LOCALHOST}:{endpoint.port}{PREFIX}"
        opening(url)
        return UiOpened(url, served=False)

    said = opened_once_listening(acting.report, opening)
    served = late(SERVING, HomeServes).serve(acting.settings, ServeHome(port=0, plain=plain), this, said)
    return UiOpened(f"{served.url}{PREFIX}", served=True)


def _shown_opened(opened: UiOpened, style: Style) -> Shown:
    if opened.served:
        return Shown((), (labelled("done", f"stopped serving {printable(opened.url)}", Tone.DONE, style),))
    return Shown((), (labelled("ui", printable(opened.url)),))


def _ui_run(namespace: argparse.Namespace, context: Context) -> Shown:
    this = ThisSift(context.version, context.platform)
    opened = _ui(acting(context), request_of(OpenUi, namespace), context.browse, this, plain=not context.drawn_in_place)
    return Shown((as_json(opened),), ()) if context.json else _shown_opened(opened, context.style)


def _stopped(served: Served, style: Style) -> Shown:
    if not served.url:
        return Shown((), ())
    return Shown((), (labelled("done", f"stopped serving {printable(served.url)}", Tone.DONE, style),))


COMMANDS: Mapping[str, Command] = MappingProxyType(
    {
        "serve": Command(_serve_run),
        "worker": Command(_lend_run),
        "ui": Command(_ui_run),
    }
)

if TYPE_CHECKING:
    from sift.interfaces.server import serving as _serving
    from sift.interfaces.worker import serving as _worker

    _SERVES: HomeServes = _serving
    _LENDS: ModelsLent = _worker
