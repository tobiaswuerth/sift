import base64
import hashlib
import http.client
import math
import socket
import ssl
import time
from collections.abc import Buffer, Callable, Sequence
from dataclasses import dataclass, replace
from functools import partial
from typing import cast, final, override

from sift.api.errors import ModelUnavailableError, SiftError
from sift.api.serving import WORKER_VARIABLE, MachineAddress
from sift.remote.pulses import never_silent

CONNECT_SECONDS = 10.0
ANSWER_SECONDS = 600.0
LOOK_SECONDS = 1.0
OVERDUE = "The read operation timed out"
REACH_REMEDY = f"start the worker on that machine and let it through its firewall, or unset {WORKER_VARIABLE}"
KEY_REMEDY = f"copy the address the worker prints into {WORKER_VARIABLE} again"


@dataclass(frozen=True, slots=True)
class Spoken:
    unresolved: str
    other_certificate: str
    reach_remedy: str
    key_remedy: str
    fails: Callable[[str, str], SiftError]


WORKER_SPOKEN = Spoken(
    "worker {host} resolves to no address this Python can connect to",
    "worker {address} shows another certificate than its key: not that worker",
    REACH_REMEDY,
    KEY_REMEDY,
    ModelUnavailableError,
)

type Resolve = Callable[[str, int], Sequence[tuple[int, object]]]


@dataclass(frozen=True, slots=True)
class Waits:
    connect: float = CONNECT_SECONDS
    answer: float = ANSWER_SECONDS
    clock: Callable[[], float] = time.perf_counter


WAITS = Waits()


def addresses(host: str, port: int) -> list[tuple[int, object]]:
    return [(family, found[0]) for family, _, _, _, found in socket.getaddrinfo(host, port, type=socket.SOCK_STREAM)]


def fingerprint(der: bytes) -> str:
    return base64.urlsafe_b64encode(hashlib.sha256(der).digest()).rstrip(b"=").decode()


def shows(der: bytes | None, pin: str) -> bool:
    return der is not None and fingerprint(der) == pin


class GivenUpError(TimeoutError):
    pass


@final
class WithinDeadline(ssl.SSLSocket):
    deadline: float = math.inf
    clock: Callable[[], float] = time.perf_counter
    given_up: Callable[[], str | None] = partial(never_silent, "")

    def exchanged_within(self, waits: Waits) -> None:
        self.clock = waits.clock
        self.deadline = waits.clock() + waits.answer

    def _left(self) -> float:
        left = self.deadline - self.clock()
        if left <= 0:
            raise TimeoutError(OVERDUE)
        return left

    def _looking(self, operate: Callable[[], int]) -> int:
        while True:
            self.settimeout(min(self._left(), LOOK_SECONDS))
            try:
                return operate()
            except TimeoutError:
                said = self.given_up()
                if said is not None:
                    raise GivenUpError(said) from None

    @override
    def send(self, data: Buffer, flags: int = 0) -> int:
        return self._looking(partial(super().send, data, flags))

    @override
    def recv_into(self, buffer: Buffer, nbytes: int | None = None, flags: int = 0) -> int:
        return self._looking(partial(super().recv_into, buffer, nbytes, flags))


def unverified_tls() -> ssl.SSLContext:
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    tls.sslsocket_class = WithinDeadline
    tls.minimum_version = ssl.TLSVersion.TLSv1_2
    tls.check_hostname = False
    tls.verify_mode = ssl.CERT_NONE
    return tls


def _connected(ips: Sequence[str], port: int, seconds: float) -> socket.socket:
    *others, last = ips
    for ip in others:
        try:
            return socket.create_connection((ip, port), seconds)
        except OSError:
            continue
    return socket.create_connection((last, port), seconds)


@final
class PinnedConnection(http.client.HTTPSConnection):
    def __init__(
        self,
        worker: MachineAddress,
        resolve: Resolve,
        waits: Waits = WAITS,
        spoken: Spoken = WORKER_SPOKEN,
        silence: Callable[[str], str | None] = never_silent,
    ) -> None:
        self.tls: ssl.SSLContext = unverified_tls()
        super().__init__(worker.host, worker.port, timeout=waits.answer, context=self.tls)
        self.worker: MachineAddress = worker
        self.spoken: Spoken = spoken
        self.resolve: Resolve = resolve
        self.waits: Waits = waits
        self.silence: Callable[[str], str | None] = silence

    @override
    def connect(self) -> None:
        reachable = [(family, ip) for family, ip in self.resolve(self.host, self.port) if isinstance(ip, str)]
        if not reachable:
            said = self.spoken.unresolved.format(host=self.worker.host)
            raise self.spoken.fails(said, self.spoken.reach_remedy)
        ordered = sorted(reachable, key=lambda each: each[0] != socket.AF_INET)
        raw = _connected([ip for _, ip in ordered], self.port, self.waits.connect)
        raw.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        held = self.tls.wrap_socket(raw, server_hostname=self.host)
        held.settimeout(self.waits.answer)
        if not shows(held.getpeercert(binary_form=True), self.worker.pin):
            held.close()
            said = self.spoken.other_certificate.format(address=self.worker.address)
            raise self.spoken.fails(said, self.spoken.key_remedy)
        cast("WithinDeadline", held).given_up = partial(self.silence, self.worker.address)
        self.sock = held

    def opened(self) -> None:
        started = self.waits.clock()
        self.connect()
        left = self.waits.answer - (self.waits.clock() - started)
        cast("WithinDeadline", self.sock).exchanged_within(replace(self.waits, answer=left))
