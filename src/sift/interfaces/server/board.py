import logging
import threading
import time
from collections import Counter, deque
from collections.abc import Callable, Generator, Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field, replace
from itertools import count
from pathlib import Path
from typing import Protocol

from sift.api.board import HomeBoard, PeerShown, QueryShown, QueryState, WorkerBoard
from sift.api.collections import Audience
from sift.api.events import Reporter
from sift.api.jobs import ServedJob
from sift.api.serving import MachineAddress, machine_address
from sift.api.sharing import CONNECTED_ADDRESS
from sift.interfaces.server.bodies import LOGGER
from sift.interfaces.server.idle import STOP_SECONDS
from sift.remote.pulses import Pulses
from sift.storage.connections import connections

QUERIES = frozenset({"search", "vsearch", "query", "mentions", "similar", "get", "candidates"})
FAILED_SHOWN_SECONDS = 5.0
MINUTE_SECONDS = 60.0
HOUR_MINUTES = 60
WAITED_ON = (QueryState.ASKING, QueryState.MODEL)
SHOW_EVERY_SECONDS = 0.25
UNSHOWN = "the panel of queries, machines and work could not be drawn"


@dataclass(slots=True)
class Hourly:
    minutes: dict[int, tuple[int, int]] = field(default_factory=dict[int, tuple[int, int]])

    def counted(self, now: float, *, done: bool) -> None:
        self._forgotten(now)
        minute = int(now // MINUTE_SECONDS)
        finished, failed = self.minutes.get(minute, (0, 0))
        self.minutes[minute] = (finished + done, failed + (not done))

    def counts(self, now: float) -> tuple[int, int]:
        self._forgotten(now)
        return sum(done for done, _ in self.minutes.values()), sum(failed for _, failed in self.minutes.values())

    def _forgotten(self, now: float) -> None:
        oldest = int(now // MINUTE_SECONDS) - HOUR_MINUTES
        for minute in [each for each in self.minutes if each <= oldest]:
            del self.minutes[minute]


@dataclass(slots=True)
class _InFlight:
    kind: str
    asked_by: Audience
    began: bool = False
    stages: Counter[QueryState] = field(default_factory=Counter[QueryState])

    def state(self) -> QueryState:
        if not self.began:
            return QueryState.QUEUED
        return next((each for each in WAITED_ON if self.stages[each]), QueryState.SEARCHING)


@dataclass(slots=True, eq=False)
class Board:
    clock: Callable[[], float]
    lock: threading.Lock = field(default_factory=threading.Lock)
    asking: dict[int, _InFlight] = field(default_factory=dict[int, _InFlight])
    numbers: Iterator[int] = field(default_factory=count)
    hourly: Hourly = field(default_factory=Hourly)
    failures: deque[tuple[float, QueryShown]] = field(default_factory=deque[tuple[float, QueryShown]])

    def asked(self, kind: str, asked_by: Audience) -> int | None:
        if kind not in QUERIES:
            return None
        with self.lock:
            number = next(self.numbers)
            self.asking[number] = _InFlight(kind, asked_by)
        return number

    def began(self, number: int | None) -> None:
        if number is None:
            return
        with self.lock:
            self.asking[number].began = True

    @contextmanager
    def staged(self, number: int | None, state: QueryState) -> Generator[None]:
        if number is None:
            yield
            return
        with self.lock:
            self.asking[number].stages[state] += 1
        try:
            yield
        finally:
            with self.lock:
                self.asking[number].stages[state] -= 1

    def ended(self, number: int | None, *, answered: bool) -> None:
        if number is None:
            return
        now = self.clock()
        with self.lock:
            gone = self.asking.pop(number)
            self.hourly.counted(now, done=answered)
            self._forgotten(now)
            if not answered:
                self.failures.append((now, QueryShown(gone.kind, QueryState.FAILED, gone.asked_by)))

    def queried(self) -> HomeBoard:
        now = self.clock()
        with self.lock:
            self._forgotten(now)
            asking = tuple(QueryShown(each.kind, each.state(), each.asked_by) for each in self.asking.values())
            failing = tuple(shown for _, shown in self.failures)
            answered, failed = self.hourly.counts(now)
        return HomeBoard(asking + failing, answered, failed)

    def _forgotten(self, now: float) -> None:
        while self.failures and now - self.failures[0][0] > FAILED_SHOWN_SECONDS:
            self.failures.popleft()


class Listed(Protocol):
    def listed(self) -> tuple[ServedJob, ...]: ...


@dataclass(frozen=True, slots=True)
class Watched:
    board: Board
    pulses: Pulses
    home: Path
    worker: MachineAddress | None
    jobs: Listed
    clock: Callable[[], float] = time.perf_counter

    def shown(self) -> HomeBoard:
        now = self.clock()
        known = connections(self.home)
        machines = tuple(self._peer(one.name, machine_address(one.address, CONNECTED_ADDRESS), now) for one in known)
        worker = None if self.worker is None else self._peer(self.worker.host, self.worker, now)
        return replace(self.board.queried(), machines=machines, worker=worker, jobs=self.jobs.listed())

    def _peer(self, name: str, address: MachineAddress, now: float) -> PeerShown:
        pulse = self.pulses.of(address.address)
        heard = None if pulse.heard_at is None else float(round(now - pulse.heard_at))
        return PeerShown(name, address.address, pulse.missed, pulse.round_trip, heard, pulse.reason, pulse.knows_pings)


type ShownBoard = HomeBoard | WorkerBoard


def shown_until(report: Reporter, shown: Callable[[], ShownBoard], stop: threading.Event, every: float) -> None:
    last: ShownBoard | None = None
    failed = ""
    while not stop.wait(every):
        try:
            board = shown()
        except RecursionError:
            raise
        except Exception as error:
            said = f"{type(error).__name__}: {error}"
            if said != failed:
                logging.getLogger(LOGGER).exception(UNSHOWN)
            failed = said
            continue
        if board != last:
            report(board)
        last, failed = board, ""


@contextmanager
def showing(report: Reporter, shown: Callable[[], ShownBoard], every: float = SHOW_EVERY_SECONDS) -> Generator[None]:
    stop = threading.Event()
    thread = threading.Thread(target=shown_until, args=(report, shown, stop, every), name="sift-board", daemon=True)
    thread.start()
    try:
        yield
    finally:
        stop.set()
        thread.join(STOP_SECONDS)
