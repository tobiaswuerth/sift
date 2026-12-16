import asyncio
import hmac
import json
import logging
import threading
import time
from collections.abc import AsyncIterator, Awaitable, Callable, Iterator, Mapping
from concurrent.futures import Future, ThreadPoolExecutor
from contextlib import nullcontext
from dataclasses import dataclass, field, replace
from functools import partial
from pathlib import Path
from types import MappingProxyType
from typing import TYPE_CHECKING

from starlette.exceptions import HTTPException
from starlette.requests import Request
from starlette.responses import JSONResponse, Response, StreamingResponse
from starlette.routing import Route

from sift.api.board import HomeBoard
from sift.api.collections import Audience
from sift.api.errors import InternalError, InvalidRequestError, NotFoundError, Problem, SiftError, system_failure
from sift.api.events import EVENT_TAGS, Event, Noted, Reporter
from sift.api.ids import CollectionId
from sift.api.wire import CONTRACT, CONTRACT_HEADER, Json, contract_text, encoded, encoded_error
from sift.app.kept_decoded import KeptDecoded
from sift.app.resident import ResidentCodes
from sift.app.sharing import Machines
from sift.domain.text.wording import counted
from sift.interfaces.acts.acting import HOMES, Acting
from sift.interfaces.server.activity import Activity
from sift.interfaces.server.board import Board
from sift.interfaces.server.bodies import (
    BODY_SECONDS,
    LOGGER,
    NO_JSON,
    UnreadBody,
    body_of,
    drained,
    json_of,
)
from sift.interfaces.server.endpoint import Installed
from sift.interfaces.server.gate import Gate
from sift.interfaces.server.handled import Handled
from sift.interfaces.server.jobs import HeldJob, Jobs, stopped_error
from sift.interfaces.server.progress import Coalesced
from sift.interfaces.server.results import KeptResults, Moment
from sift.interfaces.server.staging import staged
from sift.remote.pulses import never_silent
from sift.settings import Settings
from sift.storage.catalog import known_collections
from sift.storage.connections import SEEING_MACHINES, connections
from sift.storage.readers import ReaderAllowance
from sift.storage.watching import HomeWatch

if TYPE_CHECKING:
    from sift.inference.models import Models

HOSTS = ("127.0.0.1", "localhost")
LINES = "application/x-ndjson; charset=utf-8"
ALIVE_SECONDS = 30.0
ALIVE = b'{"alive": true}\n'
END = b""
WAITING = "this command waits for {count} ahead of it: sift {command} (job {number}) runs now; see them with sift jobs"
UNAUTHORIZED = InvalidRequestError(
    "no token, or a wrong one", "send the token sift serve keeps in its user's own folder", code=Problem.UNAUTHORIZED
)
UNKNOWN = NotFoundError("no such command", "send one of sift's commands to /api/COMMAND")
NOT_BY_POST = 405
POSTED_ALONE = InvalidRequestError("a command is sent by POST", "POST its request as JSON to /api/COMMAND")
FAILED_REMEDY = "see the home process's log in SIFT_HOME/logs, and report it"
UNLISTED_AFTER = "the collections could not be listed after %s: nothing of a store stays in memory"
SPOKEN = MappingProxyType({CONTRACT_HEADER: contract_text(CONTRACT)})
CLOSING = MappingProxyType({"Connection": "close"})


@dataclass(frozen=True, slots=True, eq=False)
class Serving:
    settings: Settings
    token: str
    version: str
    models: "Models"
    codes: ResidentCodes
    decoded: KeptDecoded
    results: KeptResults
    watch: HomeWatch
    writer: ThreadPoolExecutor
    pool: ThreadPoolExecutor
    activity: Activity
    alive_every: float = ALIVE_SECONDS
    body_seconds: float = BODY_SECONDS
    gate: Gate = field(default_factory=Gate)
    jobs: Jobs = field(default_factory=Jobs)
    clock: Callable[[], float] = time.perf_counter
    readers_ahead: ReaderAllowance = field(default_factory=ReaderAllowance)
    installed: Installed = field(default_factory=Installed)
    machines: Machines = HOMES
    board: Board = field(default_factory=partial(Board, time.perf_counter))
    shown: Callable[[], HomeBoard] = HomeBoard
    silence: Callable[[str], str | None] = never_silent


def _line(value: Json) -> bytes:
    return json.dumps(value, ensure_ascii=False, allow_nan=False).encode() + b"\n"


def _noted(noted: Noted) -> bytes:
    return _line({"event": EVENT_TAGS[Noted], "data": encoded(noted)})


def _refused(error: SiftError, status: int) -> JSONResponse:
    return JSONResponse({"error": encoded_error(error)}, status_code=status, headers=dict(SPOKEN))


@dataclass(frozen=True, slots=True)
class Sent:
    name: str
    handled: Handled
    data: object
    audience: Audience
    asked: int | None = None


def acting_of(serving: Serving, report: Reporter, audience: Audience) -> Acting:
    return Acting(
        serving.settings,
        report,
        time.perf_counter,
        lambda: serving.models,
        audience,
        serving.codes,
        serving.decoded,
        serving.jobs,
        serving.readers_ahead,
        serving.machines,
        serving.shown,
        serving.silence,
    )


def _searched(home: Path) -> set[tuple[Path, CollectionId]]:
    return {(one.store, one.id) for one in known_collections(home) if one.active}


def _resident_of_the_searched_alone(serving: Serving, written: str) -> None:
    try:
        searched = _searched(serving.settings.home)
    except (SiftError, OSError):
        logging.getLogger(LOGGER).exception(UNLISTED_AFTER, written)
        searched = set[tuple[Path, CollectionId]]()
    serving.codes.kept_only(searched)
    serving.decoded.kept_only(searched)


def _written(serving: Serving, sent: Sent, report: Reporter, alive: Callable[[], None]) -> object:
    with serving.gate.alone(report, alive=alive) if sent.handled.alone else nullcontext():
        serving.results.written()
        try:
            serving.watch.let_go()
            return sent.handled.run(acting_of(serving, report, sent.audience), sent.data)
        finally:
            try:
                _resident_of_the_searched_alone(serving, sent.name)
            finally:
                serving.results.written()


def _moment(serving: Serving) -> Moment:
    return Moment(serving.results.seen(), serving.watch.seen())


def _read(serving: Serving, sent: Sent, report: Reporter, noted: threading.Event) -> object:
    number = serving.board.asked(sent.name, sent.audience) if sent.asked is None else sent.asked
    serving.board.began(number)
    answered = False
    try:
        with serving.gate.shared(report) if sent.handled.reads_stores else nullcontext():
            answer = _answered(serving, replace(sent, asked=number), report, noted)
        answered = True
        return answer
    finally:
        serving.board.ended(number, answered=answered)


def _asks_others(serving: Serving, audience: Audience) -> bool:
    return audience in SEEING_MACHINES and bool(connections(serving.settings.home))


def _answered(serving: Serving, sent: Sent, report: Reporter, noted: threading.Event) -> object:
    acting = staged(acting_of(serving, report, sent.audience), serving.board, sent.asked)
    if sent.handled.kept is None or _asks_others(serving, sent.audience):
        return sent.handled.run(acting, sent.data)
    key = f"{sent.audience.value} {sent.handled.kept(sent.data)}"
    before = _moment(serving)
    found = serving.results.found(key, before)
    if found is not None:
        return found
    answer = sent.handled.run(acting, sent.data)
    if not noted.is_set():
        serving.results.keep(key, answer, before, _moment(serving))
    return answer


def _answer(serving: Serving, sent: Sent, report: Reporter, noted: threading.Event, job: HeldJob | None) -> object:
    if job is None:
        return _read(serving, sent, report, noted)
    serving.jobs.began(job)
    return _written(serving, sent, serving.jobs.reporting(job, report), partial(serving.jobs.alive, job))


def unheard(_event: Event) -> None:
    return None


def read_for(serving: Serving, sent: Sent) -> object:
    return _read(serving, sent, unheard, threading.Event())


def run_job(serving: Serving, sent: Sent, job: HeldJob) -> object:
    try:
        return _answer(serving, sent, unheard, threading.Event(), job)
    except (SiftError, OSError):
        raise
    except Exception:
        logging.getLogger(LOGGER).exception("%s failed", sent.name)
        raise
    finally:
        serving.jobs.ended(job)


@dataclass(frozen=True, slots=True)
class _Lines:
    loop: asyncio.AbstractEventLoop
    queue: "asyncio.Queue[tuple[bytes, ...]]"
    gone: threading.Event

    def put(self, *lines: bytes) -> None:
        if not self.gone.is_set() and not self.loop.is_closed():
            self.loop.call_soon_threadsafe(self.queue.put_nowait, lines)


def _final(serving: Serving, sent: Sent, report: Reporter, noted: threading.Event, job: HeldJob | None) -> bytes:
    started = time.perf_counter()
    try:
        answer = _answer(serving, sent, report, noted, job)
    except (SiftError, OSError) as error:
        refused = system_failure(error) if isinstance(error, OSError) else error
        logging.getLogger(LOGGER).info("%s refused: %s", sent.name, refused.code.value)
        return _line({"error": encoded_error(refused)})
    except RecursionError:
        raise
    except Exception as error:
        logging.getLogger(LOGGER).exception("%s failed", sent.name)
        failed = InternalError(f"the home process failed: {type(error).__name__}: {error}", FAILED_REMEDY)
        return _line({"error": encoded_error(failed)})
    logging.getLogger(LOGGER).info("%s answered in %.2f s", sent.name, time.perf_counter() - started)
    return _line({"answer": encoded(answer)})


def _ran(serving: Serving, sent: Sent, lines: _Lines, job: HeldJob | None) -> None:
    noted = threading.Event()

    def said(event: Event) -> None:
        if isinstance(event, Noted):
            noted.set()
        lines.put(_line({"event": EVENT_TAGS[type(event)], "data": encoded(event)}))

    report, final = Coalesced(said, serving.clock), tuple[bytes, ...]()
    try:
        final = (_final(serving, sent, report, noted, job),)
    finally:
        report.flush()
        if job is not None:
            serving.jobs.ended(job)
        lines.put(*final, END)


def _unrun(lines: _Lines, ran: Future[object]) -> None:
    if ran.cancelled():
        lines.put(_line({"error": encoded_error(stopped_error())}), END)


def _submitted(serving: Serving, sent: Sent, lines: _Lines, job: HeldJob | None) -> Future[object]:
    run = partial(_ran, serving, sent, lines, job)
    if job is None:
        return serving.pool.submit(run)
    ran = serving.jobs.submitted(serving.writer, job, run)
    ran.add_done_callback(partial(_unrun, lines))
    return ran


def _waiting(serving: Serving, job: HeldJob) -> Iterator[bytes]:
    if ahead := serving.jobs.ahead(job):
        said = WAITING.format(count=counted(len(ahead), "job"), command=ahead[0].command, number=ahead[0].number)
        yield _noted(Noted(said))


async def _streamed(serving: Serving, given: Sent) -> AsyncIterator[bytes]:
    sent = replace(given, asked=serving.board.asked(given.name, given.audience))
    lines = _Lines(asyncio.get_running_loop(), asyncio.Queue(), threading.Event())
    job = serving.jobs.queued(sent.name) if sent.handled.writes else None
    waiting = () if job is None else tuple(_waiting(serving, job))
    told = (*map(_noted, serving.installed.replaced()), *waiting)
    ran = _submitted(serving, sent, lines, job)
    getting = asyncio.ensure_future(lines.queue.get())
    try:
        for line in told:
            yield line
        while True:
            if not (await asyncio.wait({getting}, timeout=serving.alive_every))[0]:
                yield ALIVE
                continue
            batch = getting.result()
            for line in batch:
                if line != END:
                    yield line
            if END in batch:
                break
            getting = asyncio.ensure_future(lines.queue.get())
    finally:
        lines.gone.set()
        getting.cancel()
        if job is not None and not ran.done():
            job.watched = False
    if not ran.cancelled():
        await asyncio.wrap_future(ran)


async def _unadmitted(serving: Serving, request: Request) -> Response:
    await drained(request.receive, serving.body_seconds)
    refused = _refused(UNAUTHORIZED, 401)
    refused.headers.update(CLOSING)
    return refused


@dataclass(frozen=True, slots=True)
class Door:
    token: str | None = None
    header: str | None = None
    audiences: Mapping[str, Audience] = MappingProxyType({})
    default: Audience = Audience.PEOPLE


LOCAL = Door()


def _audience(door: Door, request: Request) -> Audience | None:
    given = None if door.header is None else request.headers.get(door.header)
    return door.default if given is None else door.audiences.get(given)


def _unknown_audience(door: Door) -> InvalidRequestError:
    return InvalidRequestError(f"{door.header} names no audience", f"send one of: {', '.join(door.audiences)}")


def _admitted(serving: Serving, door: Door, request: Request) -> bool:
    given = (request.headers.get("authorization") or "").encode()
    return hmac.compare_digest(given, f"Bearer {serving.token if door.token is None else door.token}".encode())


async def pinged(serving: Serving, door: Door, request: Request) -> Response:
    if not _admitted(serving, door, request):
        return await _unadmitted(serving, request)
    await drained(request.receive, serving.body_seconds)
    return Response(status_code=204, headers=dict(SPOKEN))


async def _command(serving: Serving, name: str, handled: Handled, door: Door, request: Request) -> Response:
    if not _admitted(serving, door, request):
        return await _unadmitted(serving, request)
    audience = _audience(door, request)
    if audience is None:
        await drained(request.receive, serving.body_seconds)
        return _refused(_unknown_audience(door), 400)
    body = await body_of(request, seconds=serving.body_seconds)
    if isinstance(body, UnreadBody):
        return _refused(body.error, body.status)
    try:
        data = json_of(body)
    except InvalidRequestError as refused:
        return _refused(refused, 400)
    except ValueError:
        return _refused(NO_JSON, 400)
    sent = Sent(name, handled, data, audience)
    return StreamingResponse(_streamed(serving, sent), media_type=LINES, headers=dict(SPOKEN))


async def unknown_command(_request: Request, error: Exception) -> Response:
    if isinstance(error, HTTPException) and error.status_code == NOT_BY_POST:
        answer = _refused(POSTED_ALONE, NOT_BY_POST)
        answer.headers["Allow"] = "POST"
        return answer
    return _refused(UNKNOWN, 404)


def command_route(serving: Serving, name: str, handled: Handled, door: Door = LOCAL) -> Route:
    answer: Callable[[Request], Awaitable[Response]] = partial(_command, serving, name, handled, door)
    return Route(f"/api/{name}", answer, methods=["POST"])
