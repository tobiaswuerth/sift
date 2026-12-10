from dataclasses import dataclass
from enum import StrEnum

from sift.api.collections import Audience
from sift.api.jobs import ServedJob
from sift.api.requests import Request


class QueryState(StrEnum):
    QUEUED = "queued"
    SEARCHING = "searching"
    ASKING = "asking"
    MODEL = "model"
    FAILED = "failed"


@dataclass(frozen=True, slots=True)
class QueryShown:
    kind: str
    state: QueryState
    asked_by: Audience


@dataclass(frozen=True, slots=True)
class PeerShown:
    name: str
    address: str
    missed: int = 0
    round_trip: float | None = None
    heard: float | None = None
    reason: str = ""
    pinged: bool = True


@dataclass(frozen=True, slots=True)
class HomeBoard:
    queries: tuple[QueryShown, ...] = ()
    answered: int = 0
    failed: int = 0
    machines: tuple[PeerShown, ...] = ()
    worker: PeerShown | None = None
    jobs: tuple[ServedJob, ...] = ()


@dataclass(frozen=True, slots=True)
class WorkShown:
    kind: str
    running: bool
    asked_by: str


@dataclass(frozen=True, slots=True)
class ClientShown:
    address: str
    heard: float


@dataclass(frozen=True, slots=True)
class WorkerBoard:
    model: str
    resting: bool
    work: tuple[WorkShown, ...] = ()
    done: int = 0
    failed: int = 0
    clients: tuple[ClientShown, ...] = ()


@dataclass(frozen=True, slots=True)
class ShowBoard(Request):
    pass
