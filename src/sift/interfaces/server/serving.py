import asyncio
import errno
import logging
import os
import re
import secrets
import signal
import socket
import threading
import time
from collections.abc import Callable, Coroutine, Generator, Mapping
from concurrent.futures import ThreadPoolExecutor
from contextlib import AbstractContextManager, closing, contextmanager
from dataclasses import dataclass
from functools import partial
from importlib.metadata import distribution
from pathlib import Path
from types import FrameType
from typing import Protocol, cast, override

import uvicorn
from starlette.types import ASGIApp

from sift.api.errors import InvalidRequestError, Problem, StoreUnavailableError, field_at_fault
from sift.api.events import Listening, Noted, Reporter, Sharing
from sift.api.package import PACKAGE
from sift.api.serving import EVERY_INTERFACE, Served, ServeHome, reached_at
from sift.api.wire import CONTRACT
from sift.app.kept_decoded import KeptDecoded
from sift.app.questions import RememberedQuestions
from sift.app.resident import ResidentCodes
from sift.interfaces.acts.acting import fresh_models
from sift.interfaces.server.activity import Activity
from sift.interfaces.server.app import ALIVE_SECONDS, Serving
from sift.interfaces.server.bodies import BODY_SECONDS, LOGGER
from sift.interfaces.server.endpoint import (
    SERVER,
    SERVING,
    Endpoint,
    ThisSift,
    installed_at,
    own_endpoint,
    readable,
    written,
)
from sift.interfaces.server.handled import HANDLED, Handled
from sift.interfaces.server.heads import HeadsInTime
from sift.interfaces.server.keys import MachineKey, sharing_key
from sift.interfaces.server.listening import MOST_SOCKETS, Refusing
from sift.interfaces.server.open_files import open_files_kept, raise_own_open_files
from sift.interfaces.server.pings import PING_EVERY_SECONDS, pinging
from sift.interfaces.server.results import KeptResults
from sift.interfaces.server.routes import served_app
from sift.interfaces.server.shared import SharedServer, shared_app, unsignalled
from sift.remote.homes import HomesOverHttps
from sift.remote.pulses import Pulses
from sift.settings import Settings, acting_on
from sift.storage.database import private_folder
from sift.storage.watching import HomeWatch
from sift.storage.writer import sole_writer

LOCALHOST = "127.0.0.1"
WORKERS = 32
ANOTHER_REMEDY = "commands are sent to it as they are; stop it to start another"
PORT_REMEDY = "give another port, or 0 for any free one"
HOST_REMEDY = "give an address of this machine, e.g. its address in your network, or 0.0.0.0 for every one"
IDLE_CHECK_SECONDS = 30.0
STOP_SECONDS = 5.0
GRACE_SECONDS = 10
KEEP_ALIVE_SECONDS = 5
MOST_CONNECTIONS = 256
STOPPING = "stopping: {jobs} stops at its next step; what it wrote so far is kept"
RESTED = "the models were idle: they wait in RAM, off the GPU, until used again"
LEFT_IDLE = "stopped: no request and no job for {seconds:,} s, as --idle-exit asks"
NOT_RESTED = "the idle models could not be let go; they are tried again"
UNLISTING_FAILED = "the endpoint file %s could not be removed: %s"
STOPPING_FAILED = "what the home process does first on stopping failed"
STOPPING_SIGNALS: tuple[int, ...] = tuple(
    cast("int", getattr(signal, name)) for name in ("SIGTERM", "SIGBREAK") if hasattr(signal, name)
)
METADATA = "{name}-{version}.dist-info/METADATA"
NAME_RUNS = re.compile(r"[-_.]+")


class Located(Protocol):
    @property
    def version(self) -> str: ...

    def locate_file(self, path: str) -> object: ...


def metadata_file(found: Callable[[str], Located] = distribution) -> Path | None:
    installed = found(PACKAGE)
    named = METADATA.format(name=NAME_RUNS.sub("_", PACKAGE), version=installed.version)
    metadata = Path(str(installed.locate_file(named)))
    return metadata if os.path.lexists(metadata) else None


def _unlisted(listed: Path) -> None:
    try:
        listed.unlink(missing_ok=True)
    except OSError as error:
        logging.getLogger(LOGGER).warning(UNLISTING_FAILED, listed, error.strerror or error)


def _stopping(serving: Serving, listed: Path, report: Reporter) -> None:
    if stopped := serving.jobs.stop_all():
        jobs = ", ".join(f"sift {job.command} (job {job.number})" for job in stopped)
        report(Noted(STOPPING.format(jobs=jobs)))
    _unlisted(listed)


class StoppingServer(uvicorn.Server):
    def __init__(self, config: uvicorn.Config, on_first_exit: Callable[[], None]) -> None:
        super().__init__(config)
        self.on_first_exit: Callable[[], None] = on_first_exit

    @override
    def handle_exit(self, sig: int, frame: FrameType | None) -> None:
        try:
            if not self.should_exit:
                self.on_first_exit()
        except RecursionError:
            raise
        except Exception:
            logging.getLogger(LOGGER).exception(STOPPING_FAILED)
        finally:
            super().handle_exit(sig, frame)


@dataclass(frozen=True, slots=True, eq=False)
class HomeServer:
    endpoint: Endpoint
    serving: Serving
    server: StoppingServer
    socket: socket.socket
    listed: Path
    shared: SharedServer | None = None

    @property
    def url(self) -> str:
        return f"http://{LOCALHOST}:{self.endpoint.port}"


def _refuse_another(settings: Settings, this: ThisSift) -> None:
    another = readable(settings, this.version, this.platform)
    if another is not None:
        said = f"another sift serves this home on port {another.port} (process {another.pid})"
        raise StoreUnavailableError(said, ANOTHER_REMEDY, code=Problem.BUSY)


def bound(port: int, host: str = LOCALHOST, most: int = MOST_SOCKETS) -> socket.socket:
    try:
        families = {found[0] for found in socket.getaddrinfo(host, port, type=socket.SOCK_STREAM)}
        family = socket.AF_INET if socket.AF_INET in families else families.pop()
        every = family == socket.AF_INET6 and host in EVERY_INTERFACE and socket.has_dualstack_ipv6()
        made = socket.create_server((host, port), family=family, dualstack_ipv6=every)
    except OSError as error:
        said = error.strerror or str(error)
        if isinstance(error, socket.gaierror) or error.errno == errno.EADDRNOTAVAIL:
            raise InvalidRequestError(f"{host} is no address of this machine: {said}", HOST_REMEDY, "host") from None
        raise InvalidRequestError(f"port {port} cannot be had: {said}", PORT_REMEDY) from None
    return Refusing(made, most)


def bound_as(bind: Callable[[int, str], socket.socket], port: int, host: str, field: str) -> socket.socket:
    with field_at_fault(field):
        return bind(port, host)


def watched_idle(release: Callable[[], bool], stop: threading.Event, every: float = IDLE_CHECK_SECONDS) -> None:
    while not stop.wait(every):
        try:
            if release():
                logging.getLogger(LOGGER).info(RESTED)
        except RecursionError:
            raise
        except Exception:
            logging.getLogger(LOGGER).exception(NOT_RESTED)


@contextmanager
def resting(release: Callable[[], bool], every: float = IDLE_CHECK_SECONDS) -> Generator[None]:
    stop = threading.Event()
    watch = threading.Thread(target=watched_idle, args=(release, stop, every), name="sift-idle", daemon=True)
    watch.start()
    try:
        yield
    finally:
        stop.set()
        watch.join(STOP_SECONDS)


def on_a_selector[T](work: Coroutine[object, object, T]) -> T:
    return asyncio.run(work, loop_factory=asyncio.SelectorEventLoop)


def _stop(server: uvicorn.Server, _ended: asyncio.Future[None]) -> None:
    server.should_exit = True


async def _until_stopped(running: HomeServer) -> None:
    shared = running.shared
    if shared is None:
        await running.server.serve(sockets=[running.socket])
        return
    others = asyncio.ensure_future(shared.server.serve(sockets=[shared.socket]))
    others.add_done_callback(partial(_stop, running.server))
    try:
        await running.server.serve(sockets=[running.socket])
    finally:
        shared.server.should_exit = True
        await others


def served_until_stopped(running: HomeServer) -> None:
    on_a_selector(_until_stopped(running))


@dataclass(frozen=True, slots=True)
class Serve:
    run: Callable[[HomeServer], None] = served_until_stopped
    handled: Mapping[str, Handled] = HANDLED
    alive_every: float = ALIVE_SECONDS
    grace_seconds: int = GRACE_SECONDS
    clock: Callable[[], float] = time.perf_counter
    idle_every: float = IDLE_CHECK_SECONDS
    keep_alive_seconds: int = KEEP_ALIVE_SECONDS
    body_seconds: float = BODY_SECONDS
    most_connections: int = MOST_CONNECTIONS
    write_endpoint: Callable[[Path, Endpoint], None] = written
    open_files: Callable[[], None] = open_files_kept
    bind: Callable[[int, str], socket.socket] = bound
    installed: Callable[[], Path | None] = metadata_file
    machine: Callable[[], str] = socket.gethostname
    ping_every: float = PING_EVERY_SECONDS


SERVE = Serve(open_files=raise_own_open_files)


@contextmanager
def reading_pool(workers: int) -> Generator[ThreadPoolExecutor]:
    pool = ThreadPoolExecutor(workers, thread_name_prefix="sift-serve")
    try:
        yield pool
    finally:
        pool.shutdown(wait=True, cancel_futures=True)


@contextmanager
def signals_sent_to(handler: Callable[[int, FrameType | None], None], signals: tuple[int, ...]) -> Generator[None]:
    kept: dict[int, signal.Handlers | int | Callable[[int, FrameType | None], object] | None] = {}
    try:
        for each in signals:
            kept[each] = signal.signal(each, handler)
        yield
    finally:
        for each, previous in kept.items():
            signal.signal(each, previous)


@contextmanager
def held(
    settings: Settings, request: ServeHome, this: ThisSift, report: Reporter, how: Serve = SERVE
) -> Generator[HomeServer]:
    private_folder(settings.home)
    listed = own_endpoint(settings)
    _refuse_another(settings, this)
    pulses = Pulses()
    with (
        closing(fresh_models(settings, pulses.silence)) as models,
        sole_writer(settings.home / SERVER, SERVING),
        bound_as(how.bind, request.port, LOCALHOST, "port") as listening,
        reading_pool(WORKERS) as pool,
        ThreadPoolExecutor(1, thread_name_prefix="sift-write") as writer,
        resting(models.release_idle),
        pinging(settings.home, settings.worker, pulses, how.ping_every),
    ):
        listed.unlink(missing_ok=True)
        port, version = cast("tuple[str, int]", listening.getsockname())[1], this.version()
        endpoint = Endpoint(port, os.getpid(), secrets.token_urlsafe(32), version, acting_on(settings), CONTRACT)
        kept = (RememberedQuestions(models), ResidentCodes(), KeptDecoded(), KeptResults(), HomeWatch(settings.home))
        activity = Activity(how.clock)
        serving = Serving(
            settings,
            endpoint.token,
            version,
            *kept,
            writer,
            pool,
            activity,
            how.alive_every,
            how.body_seconds,
            clock=how.clock,
            installed=installed_at(how.installed(), endpoint, this.platform),
            machines=HomesOverHttps(pulses=pulses),
        )
        server = StoppingServer(
            _configured(served_app(serving, how.handled), how), partial(_stopping, serving, listed, report)
        )
        try:
            with _answering_others(settings.home, request, serving, how) as shared:
                yield HomeServer(endpoint, serving, server, listening, listed, shared)
        finally:
            serving.watch.let_go()


def _configured(app: ASGIApp, how: Serve, key: MachineKey | None = None) -> uvicorn.Config:
    return uvicorn.Config(
        app,
        http=HeadsInTime,
        log_config=None,
        access_log=False,
        lifespan="off",
        timeout_graceful_shutdown=how.grace_seconds,
        timeout_keep_alive=how.keep_alive_seconds,
        limit_concurrency=how.most_connections,
        ssl_certfile=None if key is None else str(key.certificate),
        ssl_keyfile=None if key is None else str(key.private_key),
    )


@contextmanager
def _answering_others(home: Path, request: ServeHome, serving: Serving, how: Serve) -> Generator[SharedServer | None]:
    if request.host is None:
        yield None
        return
    key = sharing_key(home)
    with bound_as(how.bind, request.share_port, request.host, "share_port") as listening:
        server = unsignalled(_configured(shared_app(serving, key.token), how, key), key)
        port = cast("tuple[str, int]", listening.getsockname())[1]
        yield SharedServer(key, server, listening, port, request.host)


@contextmanager
def listing(running: HomeServer, write: Callable[[Path, Endpoint], None]) -> Generator[None]:
    write(running.listed, running.endpoint)
    try:
        yield
    finally:
        _unlisted(running.listed)


def _interrupted(_signal: int, _frame: FrameType | None) -> None:
    raise KeyboardInterrupt


def stopped_as_by_ctrl_c() -> AbstractContextManager[None]:
    return signals_sent_to(_interrupted, STOPPING_SIGNALS)


def watched_leaving(running: HomeServer, seconds: int, stop: threading.Event, every: float) -> None:
    serving = running.serving
    while not stop.wait(every):
        if serving.activity.idle_for() >= seconds and not serving.jobs.listed():
            logging.getLogger(LOGGER).info(LEFT_IDLE.format(seconds=seconds))
            _unlisted(running.listed)
            running.server.should_exit = True
            return


@contextmanager
def _leaving_when_idle(running: HomeServer, seconds: int | None, every: float) -> Generator[None]:
    if seconds is None:
        yield
        return
    stop = threading.Event()
    args = (running, seconds, stop, every)
    watch = threading.Thread(target=watched_leaving, args=args, name="sift-leaving", daemon=True)
    watch.start()
    try:
        yield
    finally:
        stop.set()
        watch.join(STOP_SECONDS)


def serve(settings: Settings, request: ServeHome, this: ThisSift, report: Reporter, how: Serve = SERVE) -> Served:
    how.open_files()
    with (
        stopped_as_by_ctrl_c(),
        held(settings, request, this, report, how) as running,
        signals_sent_to(running.server.handle_exit, (signal.SIGINT, *STOPPING_SIGNALS)),
        listing(running, how.write_endpoint),
        _leaving_when_idle(running, request.idle_exit, how.idle_every),
    ):
        report(Listening(running.url, str(settings.home)))
        if (shared := running.shared) is not None:
            report(Sharing(reached_at(shared.host, how.machine), shared.port, shared.key.key))
        how.run(running)
    return Served(running.url)
