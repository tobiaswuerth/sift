import contextlib
import http.client
import http.server
import json
import socket
import ssl
import threading
from collections.abc import Callable, Collection, Generator, Mapping, Sequence
from contextlib import contextmanager
from dataclasses import dataclass, field, replace
from typing import Protocol, cast, final

from sift.api.errors import ModelUnavailableError
from sift.api.events import Event
from sift.api.serving import MachineAddress, ServeWorker
from sift.inference.loading import PageReading, Resting
from sift.inference.remote import Remote
from sift.interfaces.server.keys import MachineKey
from sift.interfaces.worker.serving import Lend, WorkerServer, lent, worker_served_until_stopped
from sift.remote.pinned import Resolve, addresses
from sift.settings import Settings
from tests.serving import VERSION, unchecked_tls
from tests.waits import joined, until

LOOPBACK = "127.0.0.1"
TRICKLED_BYTES = 1 << 20
SIPPED_BYTES = 1 << 10
RAW_SECONDS = 30.0
QUICK = Lend(grace_seconds=1)


class Counting(Protocol):
    @property
    def tasks(self) -> Collection[object]: ...

    @property
    def total_requests(self) -> int: ...


def counted(state: Counting) -> int:
    assert until(lambda: not state.tasks), "the worker went on answering for 30 s"
    return state.total_requests


@dataclass(frozen=True, slots=True)
class LiveWorker:
    running: WorkerServer
    heard: list[Event]
    reached: list[Remote] = field(default_factory=list[Remote])

    @property
    def address(self) -> MachineAddress:
        return MachineAddress(LOOPBACK, self.running.port, self.running.key.token, self.running.key.pin)

    def remote(
        self, release: str = VERSION, address: MachineAddress | None = None, resolve: Resolve = addresses
    ) -> Remote:
        made = Remote(address or self.address, release, resolve)
        self.reached.append(made)
        return made

    def requests(self) -> int:
        return counted(self.running.server.server_state)

    def connections(self) -> set[int]:
        return {id(each) for each in self.running.server.server_state.connections}

    def closing_all(self) -> bool:
        return all(each.transport.is_closing() for each in self.running.server.server_state.connections)


@dataclass(slots=True)
class FakePages:
    read: list[bytes] = field(default_factory=list[bytes])
    threads: list[str] = field(default_factory=list[str])
    unavailable: ModelUnavailableError | None = None
    hold: threading.Event | None = None
    started: threading.Event = field(default_factory=threading.Event)
    idle: bool = False
    rests: int = 0
    pages_a_request: int = 3
    batches: list[int] = field(default_factory=list[int])

    def pages_text(self, pictures: Sequence[bytes]) -> list[str]:
        self.threads.append(threading.current_thread().name)
        self.started.set()
        if self.hold is not None:
            assert self.hold.wait(30), "the page was held for 30 s"
        if self.unavailable is not None:
            raise self.unavailable
        self.read.extend(pictures)
        self.batches.append(len(pictures))
        return [f"read {len(picture)} bytes" for picture in pictures]

    def release_idle(self) -> bool:
        self.rests += 1
        return self.idle


def offered[T](given: T) -> Callable[[Settings], T]:
    def made(_settings: Settings) -> T:
        return given

    return made


@contextmanager
def started(running: WorkerServer) -> Generator[None]:
    thread = threading.Thread(target=worker_served_until_stopped, args=(running,), daemon=True)
    thread.start()
    assert until(lambda: running.server.started), "the worker did not start within 30 s"
    try:
        yield
    finally:
        running.server.should_exit = True
        joined(thread, 30)


@contextmanager
def working(
    settings: Settings, models: Resting, version: str = VERSION, how: Lend = QUICK, pages: PageReading | None = None
) -> Generator[LiveWorker]:
    heard = list[Event]()
    asked = ServeWorker(port=0, host=LOOPBACK)
    lending = replace(how, models=offered(models), ocr=offered(pages or FakePages()))
    with (
        lent(settings, asked, version, heard.append, lending) as running,
        started(running),
    ):
        live = LiveWorker(running, heard)
        try:
            yield live
        finally:
            for each in live.reached:
                each.close()


def asked(
    worker: LiveWorker, method: str, path: str, body: object = None, *, authorization: str | None = None
) -> tuple[int, bytes]:
    connection = http.client.HTTPSConnection(LOOPBACK, worker.running.port, timeout=60, context=unchecked_tls())
    given = f"Bearer {worker.running.key.token}" if authorization is None else authorization
    sent = body if isinstance(body, bytes) or body is None else json.dumps(body).encode()
    try:
        connection.request(method, path, sent, {"Authorization": given} if given else {})
        response = connection.getresponse()
        return response.status, response.read()
    finally:
        connection.close()


@dataclass(frozen=True, slots=True)
class Trickle:
    stopped: threading.Event
    every: float = 0.1
    asking: bool = False


@dataclass(frozen=True, slots=True)
class Canning:
    held: Mapping[str, threading.Event] = field(default_factory=dict[str, threading.Event])
    trickled: Trickle | None = None
    heard: list[bytes] | None = None


@final
class CannedServer(http.server.ThreadingHTTPServer):
    answers: Mapping[str, tuple[int, bytes]] = {}
    said: Mapping[str, str] = {}
    held: Mapping[str, threading.Event] = {}
    trickled: "Trickle | None" = None
    heard: list[bytes] | None = None


@final
class CannedAnswers(http.server.BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        self._answered()

    def do_POST(self) -> None:
        trickle, left = cast("CannedServer", self.server).trickled, int(self.headers.get("Content-Length") or 0)
        while trickle is not None and trickle.asking and left > 0 and not trickle.stopped.wait(trickle.every):
            left -= len(self.rfile.read(min(left, SIPPED_BYTES)))
        body = self.rfile.read(left)
        heard = cast("CannedServer", self.server).heard
        if heard is not None:
            heard.append(body)
        self._answered()

    def _answered(self) -> None:
        server = cast("CannedServer", self.server)
        holding = server.held.get(self.path)
        if holding is not None:
            assert holding.wait(30), "the answer was held for 30 s"
        if server.trickled is not None and not server.trickled.asking:
            self._trickled(server.trickled)
            return
        status, body = server.answers[self.path]
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        for name, value in server.said.items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(body)

    def _trickled(self, trickle: "Trickle") -> None:
        self.send_response(200)
        self.send_header("Content-Length", str(TRICKLED_BYTES))
        self.end_headers()
        with contextlib.suppress(OSError):
            while not trickle.stopped.wait(trickle.every):
                self.wfile.write(b"x")
                self.wfile.flush()


@contextmanager
def canned(
    key: MachineKey,
    answers: Mapping[str, tuple[int, bytes]],
    said: Mapping[str, str] | None = None,
    how: Canning | None = None,
) -> Generator[MachineAddress]:
    server = CannedServer((LOOPBACK, 0), CannedAnswers)
    way = how or Canning()
    server.answers, server.said, server.held, server.trickled = answers, said or {}, way.held, way.trickled
    server.heard = way.heard
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.minimum_version = ssl.TLSVersion.TLSv1_2
    tls.load_cert_chain(key.certificate, key.private_key)
    server.socket = tls.wrap_socket(server.socket, server_side=True)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield MachineAddress(LOOPBACK, cast("tuple[str, int]", server.server_address)[1], key.token, key.pin)
    finally:
        server.shutdown()
        server.server_close()
        joined(thread, 30)


def nobody_listens() -> int:
    with socket.socket() as taken:
        taken.bind((LOOPBACK, 0))
        return cast("tuple[str, int]", taken.getsockname())[1]


def _answered_with(listening: socket.socket, tls: ssl.SSLContext, said: bytes) -> None:
    raw = listening.accept()[0]
    raw.settimeout(RAW_SECONDS)
    with contextlib.closing(raw), tls.wrap_socket(raw, server_side=True) as held:
        held.recv(1 << 16)
        held.sendall(said)
        with contextlib.suppress(OSError):
            while held.recv(1 << 16):
                pass


@contextmanager
def answering_raw(key: MachineKey, said: bytes) -> Generator[MachineAddress]:
    with socket.create_server((LOOPBACK, 0)) as listening:
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.minimum_version = ssl.TLSVersion.TLSv1_2
        tls.load_cert_chain(key.certificate, key.private_key)
        answering = threading.Thread(target=_answered_with, args=(listening, tls, said))
        answering.start()
        try:
            yield MachineAddress(LOOPBACK, cast("tuple[str, int]", listening.getsockname())[1], key.token, key.pin)
        finally:
            joined(answering)
