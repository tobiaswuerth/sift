import socket
import ssl
from collections.abc import Callable, Generator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, nullcontext
from dataclasses import dataclass
from functools import partial
from typing import cast

import uvicorn

from sift.api.events import Lending, Reporter
from sift.api.serving import Served, ServeWorker, reached_at
from sift.app.loading import prepared
from sift.domain.codec.codes import width_of
from sift.domain.text.embedding import RECIPE
from sift.inference.hub import OCR_MODEL
from sift.inference.lent_ocr import lent_ocr
from sift.inference.loading import PageReading, Resting
from sift.interfaces.acts.acting import own_models
from sift.interfaces.server.board import SHOW_EVERY_SECONDS, showing
from sift.interfaces.server.handshakes import HANDSHAKE_SECONDS, SHUTDOWN_SECONDS, HandshakesInTime
from sift.interfaces.server.heads import HeadsInTime
from sift.interfaces.server.idle import IDLE_CHECK_SECONDS, resting
from sift.interfaces.server.keys import WORKER_FOLDER, MachineKey, unread_key, worker_key
from sift.interfaces.server.open_files import open_files_kept, raise_own_open_files
from sift.interfaces.server.serving import bound, bound_as, on_a_selector, stopped_as_by_ctrl_c
from sift.interfaces.worker.app import REFUSED_BODY_SECONDS, Lent, worker_app
from sift.interfaces.worker.board import WorkBoard
from sift.settings import Settings
from sift.storage.database import private_folder
from sift.storage.writer import sole_writer

WORKING = "sift worker"
WIDTH_PROBE = "the width of a vector"
GRACE_SECONDS = 10
KEEP_ALIVE_SECONDS = 5
MOST_CONNECTIONS = 64


@dataclass(frozen=True, slots=True, eq=False)
class WorkerServer:
    key: MachineKey
    server: HandshakesInTime
    socket: socket.socket
    port: int


def worker_served_until_stopped(running: WorkerServer) -> None:
    on_a_selector(running.server.serve(sockets=[running.socket]))


def own_pages(settings: Settings) -> PageReading:
    return lent_ocr(settings.gpus)


@dataclass(frozen=True, slots=True)
class Lend:
    run: Callable[[WorkerServer], None] = worker_served_until_stopped
    models: Callable[[Settings], Resting] = own_models
    ocr: Callable[[Settings], PageReading] = own_pages
    machine: Callable[[], str] = socket.gethostname
    bind: Callable[[int, str], socket.socket] = bound
    grace_seconds: int = GRACE_SECONDS
    keep_alive_seconds: int = KEEP_ALIVE_SECONDS
    handshake_seconds: float = HANDSHAKE_SECONDS
    shutdown_seconds: float = SHUTDOWN_SECONDS
    refused_body_seconds: float = REFUSED_BODY_SECONDS
    idle_every: float = IDLE_CHECK_SECONDS
    show_every: float = SHOW_EVERY_SECONDS
    open_files: Callable[[], None] = open_files_kept


LEND = Lend(open_files=raise_own_open_files)


def _said(settings: Settings, models: Resting, pages: PageReading, version: str) -> dict[str, object]:
    width = width_of(models.encode([WIDTH_PROBE], query=False))
    return {
        "model": models.name,
        "width": width,
        "reranker": settings.rerank_model,
        "version": version,
        "recipe": RECIPE,
        "ocr": OCR_MODEL,
        "ocr_pages": pages.pages_a_request,
    }


def rested(models: Resting, pages: PageReading) -> Callable[[], bool]:
    def released() -> bool:
        return models.release_idle() | pages.release_idle()

    return released


@contextmanager
def lent(
    settings: Settings, request: ServeWorker, version: str, report: Reporter, how: Lend = LEND
) -> Generator[WorkerServer]:
    private_folder(settings.home)
    with sole_writer(settings.home / WORKER_FOLDER, WORKING):
        key = worker_key(settings.home)
        with bound_as(how.bind, request.port, request.host, "port") as listening:
            models = how.models(settings)
            name = models.name
            prepared(report, (models.prepare, models.prepare_ranker))
            pages, board = how.ocr(settings), WorkBoard()
            said = _said(settings, models, pages, version)
            shown = nullcontext() if request.plain else showing(report, partial(board.shown, name), how.show_every)
            with (
                ThreadPoolExecutor(1, thread_name_prefix="sift-worker") as work,
                ThreadPoolExecutor(1, thread_name_prefix="sift-ocr") as reading,
                resting(board.rested(rested(models, pages)), how.idle_every),
                shown,
            ):
                config = uvicorn.Config(
                    worker_app(Lent(key.token, models, said, work, how.refused_body_seconds, pages, reading, board)),
                    http=HeadsInTime,
                    ssl_certfile=str(key.certificate),
                    ssl_keyfile=str(key.private_key),
                    log_config=None,
                    access_log=False,
                    lifespan="off",
                    timeout_graceful_shutdown=how.grace_seconds,
                    timeout_keep_alive=how.keep_alive_seconds,
                    limit_concurrency=MOST_CONNECTIONS,
                )
                try:
                    config.load()
                except ssl.SSLError as error:
                    raise unread_key(key.certificate.parent, error) from None
                cast("ssl.SSLContext", config.ssl).minimum_version = ssl.TLSVersion.TLSv1_2
                port = cast("tuple[str, int]", listening.getsockname())[1]
                server = HandshakesInTime(config, how.handshake_seconds, how.shutdown_seconds)
                yield WorkerServer(key, server, listening, port)


def lend(settings: Settings, request: ServeWorker, version: str, report: Reporter, how: Lend = LEND) -> Served:
    how.open_files()
    machine = reached_at(request.host, how.machine)
    with stopped_as_by_ctrl_c(), lent(settings, request, version, report, how) as running:
        try:
            report(Lending(machine, running.port, running.key.key))
            how.run(running)
        except KeyboardInterrupt:
            running.server.should_exit = True
    return Served(f"https://{machine}:{running.port}")
