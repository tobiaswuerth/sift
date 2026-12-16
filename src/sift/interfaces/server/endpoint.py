import hashlib
import json
import os
import threading
from collections.abc import Callable
from dataclasses import asdict, dataclass
from pathlib import Path
from types import MappingProxyType
from typing import cast

from sift.api.errors import InvalidRequestError, Problem, StoreUnavailableError
from sift.api.events import Noted
from sift.api.wire import CONTRACT, contract_text, read_answer, understood
from sift.interfaces.console.shell import WINDOWS
from sift.settings import ActSetting, Settings, acting_on
from sift.storage.database import private_bytes
from sift.storage.store_files import WRITER_SUFFIX
from sift.storage.writer import Holder, held_by

SERVERS = "servers"
SERVER = "server"
SERVING = "sift serve"
LOCALHOST = "127.0.0.1"
ENDPOINT_SECONDS = 2.0
LOOK_EVERY_SECONDS = 0.05
STARTING = "a home process is starting or stopping, or serves another user (process {pid})"
STARTING_REMEDY = "ask again in a moment; a home process serves only the user who started it"
UNREAD = "the file in which the home process (process {pid}) says where it listens cannot be read: {path}"
UNREAD_REMEDY = "stop that process and start sift serve again"
NO_OWN_FOLDER = "no folder of the user's own is known, to keep the home process's token in"
NO_OWN_FOLDER_REMEDY = "set LOCALAPPDATA on Windows, XDG_STATE_HOME elsewhere, to an absolute folder"
KEY_CHARACTERS = 32
UNSHARED = "the home process uses {settings}"
UNSHARED_REMEDY = "stop sift serve to use yours, or start it again with them"
IDLE_SECONDS = 900
UNREADABLE = (
    "the home process on port {port} (process {pid}) runs sift {theirs}, "
    "whose contract {spoken} this sift {ours} ({contract}) cannot read"
)
REPLACED = (
    "the home process on port {port} (process {pid}) runs sift {theirs}, which was updated or removed since it started"
)
RESTART_REMEDY = (
    "stop that process ({stop}) and start sift serve again with this sift; "
    "one that sift serve --stdio started for an agent leaves by itself after {minutes} idle minutes, "
    "or as its --idle-exit says"
)
STOP = "kill {pid}"
STOPS = MappingProxyType({WINDOWS: "taskkill -PID {pid} -F"})


@dataclass(frozen=True, slots=True)
class ThisSift:
    version: Callable[[], str]
    platform: str


@dataclass(frozen=True, slots=True)
class Endpoint:
    port: int
    pid: int
    token: str
    version: str
    acting_on: tuple[ActSetting, ...] = ()
    contract: tuple[int, ...] = ()


@dataclass(frozen=True, slots=True)
class Installed:
    metadata: Path | None = None
    said: tuple[Noted, ...] = ()

    def replaced(self) -> tuple[Noted, ...]:
        return () if self.metadata is None or os.path.lexists(self.metadata) else self.said


def _restart(platform: str, pid: int) -> str:
    return RESTART_REMEDY.format(stop=STOPS.get(platform, STOP).format(pid=pid), minutes=IDLE_SECONDS // 60)


def installed_at(metadata: Path | None, endpoint: Endpoint, platform: str) -> Installed:
    said = REPLACED.format(port=endpoint.port, pid=endpoint.pid, theirs=endpoint.version)
    return Installed(metadata, (Noted(said, _restart(platform, endpoint.pid)),))


def lock_of(home: Path) -> Path:
    return home / f"{SERVER}{WRITER_SUFFIX}"


def unshared(endpoint: Endpoint, settings: Settings) -> tuple[Noted, ...]:
    ours = acting_on(settings)
    theirs = [each for each in endpoint.acting_on if each not in ours]
    said = ", ".join(each.variable + (" unset" if each.value is None else f"={each.value}") for each in theirs)
    return (Noted(UNSHARED.format(settings=said), UNSHARED_REMEDY),) if theirs else ()


def endpoint_of(state: Path, home: Path) -> Path:
    key = hashlib.sha256(os.fsencode(os.path.normcase(home.resolve()))).hexdigest()[:KEY_CHARACTERS]
    return state / SERVERS / f"{key}.json"


def own_endpoint(settings: Settings) -> Path:
    if settings.state is None:
        raise InvalidRequestError(NO_OWN_FOLDER, NO_OWN_FOLDER_REMEDY)
    return endpoint_of(settings.state, settings.home)


def written(path: Path, endpoint: Endpoint) -> None:
    private_bytes(path, json.dumps(asdict(endpoint)).encode())


def _written_by(path: Path | None, holder: Holder) -> Endpoint | None:
    if path is None:
        return None
    try:
        endpoint = read_answer(Endpoint, cast("object", json.loads(path.read_bytes())))
    except FileNotFoundError:
        return None
    except (InvalidRequestError, KeyError, ValueError, TypeError):
        raise StoreUnavailableError(UNREAD.format(pid=holder.pid, path=path), UNREAD_REMEDY) from None
    return endpoint if endpoint.pid == holder.pid else None


def found(settings: Settings, patience: float = ENDPOINT_SECONDS) -> Endpoint | None:
    listed = None if settings.state is None else endpoint_of(settings.state, settings.home)
    looked, looks = threading.Event(), max(1, round(patience / LOOK_EVERY_SECONDS))
    while (holder := held_by(lock_of(settings.home))) is not None:
        if (endpoint := _written_by(listed, holder)) is not None:
            return endpoint
        looks -= 1
        if not looks:
            raise StoreUnavailableError(STARTING.format(pid=holder.pid), STARTING_REMEDY, code=Problem.BUSY)
        looked.wait(LOOK_EVERY_SECONDS)
    return None


def readable(
    settings: Settings, version: Callable[[], str], platform: str, patience: float = ENDPOINT_SECONDS
) -> Endpoint | None:
    endpoint = found(settings, patience)
    if endpoint is None or understood(endpoint.contract):
        return endpoint
    spoken, ours = contract_text(endpoint.contract), contract_text(CONTRACT)
    said = UNREADABLE.format(
        port=endpoint.port, pid=endpoint.pid, theirs=endpoint.version, spoken=spoken, ours=version(), contract=ours
    )
    raise StoreUnavailableError(said, _restart(platform, endpoint.pid))
