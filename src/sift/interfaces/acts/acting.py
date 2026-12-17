from collections.abc import Callable
from dataclasses import dataclass
from typing import TYPE_CHECKING, Protocol

from sift.api.board import HomeBoard
from sift.api.collections import Audience
from sift.api.errors import InternalError, NotFoundError
from sift.api.events import Reporter
from sift.api.jobs import ServedJob
from sift.app.resident import READ_EACH_TIME, CodeSource, DecodedSource, decoded_each_search
from sift.app.sharing import Machines
from sift.late import late
from sift.remote.homes import HomesOverHttps
from sift.remote.pulses import never_silent
from sift.settings import Settings
from sift.storage.readers import ReaderAllowance

if TYPE_CHECKING:
    from sift.api.serving import MachineAddress
    from sift.inference.loading import Deferred, HeldModels, PageReader
    from sift.inference.models import Models
    from sift.inference.remote import Remote
    from sift.inference.worker_ocr import RemoteOcr

LOADING = "sift.inference.loading"
REMOTE = "sift.inference.remote"
WORKER_OCR = "sift.inference.worker_ocr"


NO_HOME_PROCESS = "no home process runs, so no job runs in the background"
SERVE_REMEDY = "jobs run in the background of sift serve alone"
JOBS_REMEDY = "see the jobs that run or wait with sift jobs"
NOTHING_TO_WATCH = "there is nothing to watch: no home process runs"
WATCH_REMEDY = "start sift serve, then watch it with sift top"


def no_board() -> HomeBoard:
    raise NotFoundError(NOTHING_TO_WATCH, WATCH_REMEDY)


def no_job(number: int) -> NotFoundError:
    return NotFoundError(f"there is no job {number}", JOBS_REMEDY)


class JobBoard(Protocol):
    def listed(self) -> tuple[ServedJob, ...]: ...

    def stopped(self, number: int) -> ServedJob: ...


@dataclass(frozen=True, slots=True)
class NoJobs:
    def listed(self) -> tuple[ServedJob, ...]:
        return ()

    def stopped(self, number: int) -> ServedJob:
        raise NotFoundError(f"there is no job {number}: {NO_HOME_PROCESS}", SERVE_REMEDY)


NO_JOBS = NoJobs()


HOMES = HomesOverHttps()


@dataclass(frozen=True, slots=True)
class Acting:
    settings: Settings
    report: Reporter
    clock: Callable[[], float]
    models: "Callable[[], Models]"
    audience: Audience
    codes: CodeSource = READ_EACH_TIME
    decoded: DecodedSource = decoded_each_search
    jobs: JobBoard = NO_JOBS
    readers_ahead: ReaderAllowance | None = None
    machines: Machines = HOMES
    board: Callable[[], HomeBoard] = no_board
    silence: Callable[[str], str | None] = never_silent


@dataclass(frozen=True, slots=True)
class Act[R, A]:
    name: str
    request: type[R]
    answer: object
    run: Callable[[Acting, R], A]
    writes: bool = False


def answered[T](answer: object, kind: type[T]) -> T:
    if not isinstance(answer, kind):
        raise InternalError(f"a {type(answer).__name__} came back for a {kind.__name__}", "report it")
    return answer


class Loading(Protocol):
    def deferred(self, model: str, reranker: str, gpus: str | None) -> "Deferred": ...


class Reaching(Protocol):
    def remote(self, worker: "MachineAddress", silence: Callable[[str], str | None]) -> "Remote": ...


class ReadingElsewhere(Protocol):
    def remote_ocr(self, worker: "MachineAddress", silence: Callable[[str], str | None]) -> "RemoteOcr": ...


def own_models(settings: Settings) -> "Deferred":
    return late(LOADING, Loading).deferred(settings.embed_model, settings.rerank_model, settings.gpus)


def fresh_models(settings: Settings, silence: Callable[[str], str | None] = never_silent) -> "HeldModels":
    if settings.worker is not None:
        return late(REMOTE, Reaching).remote(settings.worker, silence)
    return own_models(settings)


def worker_pages(
    settings: Settings, silence: Callable[[str], str | None] = never_silent
) -> Callable[[], "PageReader"] | None:
    worker = settings.worker
    if worker is None:
        return None

    def made() -> "PageReader":
        return late(WORKER_OCR, ReadingElsewhere).remote_ocr(worker, silence)

    return made


if TYPE_CHECKING:
    from sift.inference import loading as _loading
    from sift.inference import remote as _remote
    from sift.inference import worker_ocr as _worker_ocr

    _LOADING: Loading = _loading
    _REMOTE: Reaching = _remote
    _WORKER_OCR: ReadingElsewhere = _worker_ocr
