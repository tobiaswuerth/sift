import re
from collections.abc import Callable
from dataclasses import dataclass
from typing import Annotated
from urllib.parse import SplitResult, urlsplit

from sift.api.described import Bounds, Help, Length
from sift.api.errors import InvalidRequestError
from sift.api.requests import Request

PORT = 8765
WORKER_PORT = 8766
SHARE_PORT = 8767
MOST_PORT = 65535
MOST_IDLE_SECONDS = 604_800
STDIO = (
    "answer MCP on standard input and output, for an agent that launches this command: through the home process, "
    "started if none runs, which then leaves after 15 minutes idle"
)
IDLE_EXIT = "stop after this many seconds with no request and no job (default: never)"
PLAIN = "print log lines alone, without the live panel of queries, machines and work"
ALL_INTERFACES = "0.0.0.0"
EVERY_INTERFACE = frozenset({ALL_INTERFACES, "::"})
HOST_LENGTH = Length(1, 253)
LENT_PORT = "the port to answer other machines on, 0 for any free one"
LENT_HOST = "the address of this machine to answer on, 0.0.0.0 for every one it has, 127.0.0.1 for itself alone"
SHARED_HOST = (
    "also answer other machines, for the collections shared with them: the address of this machine to answer on, "
    "0.0.0.0 for every one it has (default: answer this machine alone)"
)
WORKER_VARIABLE = "SIFT_WORKER"
NOT_AN_ADDRESS = f"{WORKER_VARIABLE} is no address a worker prints"
ADDRESS_REMEDY = f"set {WORKER_VARIABLE} to the https://<key>@<machine>:<port> address the worker prints, or unset it"
SECURE = "https"
ROOT_PATHS = frozenset({"", "/"})
KEY_PART = re.compile(r"[A-Za-z0-9_-]+")


@dataclass(frozen=True, slots=True)
class Served:
    url: str


@dataclass(frozen=True, slots=True)
class OpenUi(Request):
    no_browser: Annotated[bool, Help("say the page's address alone, without opening it in the browser")] = False


@dataclass(frozen=True, slots=True)
class UiOpened:
    url: str
    served: bool


@dataclass(frozen=True, slots=True)
class ServeHome(Request):
    port: Annotated[
        int, Help("the port on 127.0.0.1 to answer on, 0 for any free one"), Bounds(0, MOST_PORT, grouped=False)
    ] = PORT
    stdio: Annotated[bool, Help(STDIO)] = False
    idle_exit: Annotated[int | None, Help(IDLE_EXIT), Bounds(1, MOST_IDLE_SECONDS)] = None
    host: Annotated[str | None, Help(SHARED_HOST), HOST_LENGTH] = None
    share_port: Annotated[int, Help(LENT_PORT), Bounds(0, MOST_PORT, grouped=False)] = SHARE_PORT
    plain: Annotated[bool, Help(PLAIN)] = False


@dataclass(frozen=True, slots=True)
class ServeWorker(Request):
    port: Annotated[int, Help(LENT_PORT), Bounds(0, MOST_PORT, grouped=False)] = WORKER_PORT
    host: Annotated[str, Help(LENT_HOST), HOST_LENGTH] = ALL_INTERFACES
    plain: Annotated[bool, Help(PLAIN)] = False


@dataclass(frozen=True, slots=True)
class MachineAddress:
    host: str
    port: int
    token: str
    pin: str

    @property
    def address(self) -> str:
        host = f"[{self.host}]" if ":" in self.host else self.host
        return f"{SECURE}://{host}:{self.port}"


@dataclass(frozen=True, slots=True)
class AddressWording:
    wrong: str
    remedy: str
    field: str
    port: int


WORKER_ADDRESS = AddressWording(NOT_AN_ADDRESS, ADDRESS_REMEDY, WORKER_VARIABLE, WORKER_PORT)


def _port(parts: SplitResult, default: int) -> int | None:
    try:
        found = parts.port
    except ValueError:
        return None
    return default if found is None else found


def _bare(parts: SplitResult) -> bool:
    return parts.password is None and parts.path in ROOT_PATHS and not parts.query and not parts.fragment


def _made_of_key(token: str, pin: str) -> bool:
    return KEY_PART.fullmatch(token) is not None and KEY_PART.fullmatch(pin) is not None


def machine_address(written: str, wording: AddressWording) -> MachineAddress:
    try:
        parts = urlsplit(written)
    except ValueError:
        raise InvalidRequestError(wording.wrong, wording.remedy, wording.field) from None
    token, _, pin = (parts.username or "").partition(".")
    port = _port(parts, wording.port)
    if parts.scheme != SECURE or not (parts.hostname and _made_of_key(token, pin) and port and _bare(parts)):
        raise InvalidRequestError(wording.wrong, wording.remedy, wording.field)
    return MachineAddress(parts.hostname, port, token, pin)


def reached_at(host: str, machine: Callable[[], str]) -> str:
    if host in EVERY_INTERFACE:
        return machine()
    return f"[{host}]" if ":" in host and not host.startswith("[") else host


def worker_address(written: str) -> MachineAddress:
    return machine_address(written, WORKER_ADDRESS)
