import threading
import time
from collections.abc import Callable, Iterator
from dataclasses import dataclass, field
from itertools import count

from sift.api.board import ClientShown, WorkerBoard, WorkShown
from sift.interfaces.server.board import HOUR_MINUTES, MINUTE_SECONDS, Hourly

HOUR_SECONDS = HOUR_MINUTES * MINUTE_SECONDS


@dataclass(slots=True)
class _Work:
    kind: str
    asked_by: str
    running: bool = False


@dataclass(slots=True, eq=False)
class WorkBoard:
    clock: Callable[[], float] = time.perf_counter
    lock: threading.Lock = field(default_factory=threading.Lock)
    work: dict[int, _Work] = field(default_factory=dict[int, _Work])
    numbers: Iterator[int] = field(default_factory=count)
    hourly: Hourly = field(default_factory=Hourly)
    clients: dict[str, float] = field(default_factory=dict[str, float])
    resting: bool = False

    def heard(self, client: str) -> None:
        now = self.clock()
        with self.lock:
            self._forgotten(now)
            self.clients[client] = now

    def asked(self, kind: str, client: str) -> int:
        with self.lock:
            number = next(self.numbers)
            self.work[number] = _Work(kind, client)
        return number

    def running[T](self, number: int, run: Callable[[], T]) -> T:
        with self.lock:
            self.work[number].running = True
            self.resting = False
        return run()

    def ended(self, number: int, *, done: bool) -> None:
        now = self.clock()
        with self.lock:
            del self.work[number]
            self.hourly.counted(now, done=done)

    def rested(self, release: Callable[[], bool]) -> Callable[[], bool]:
        def released() -> bool:
            if not release():
                return False
            with self.lock:
                self.resting = True
            return True

        return released

    def shown(self, model: str) -> WorkerBoard:
        now = self.clock()
        with self.lock:
            self._forgotten(now)
            work = tuple(WorkShown(each.kind, each.running, each.asked_by) for each in self.work.values())
            heard = sorted(self.clients.items(), key=lambda each: -each[1])
            clients = tuple(ClientShown(client, float(round(now - at))) for client, at in heard)
            done, failed = self.hourly.counts(now)
            return WorkerBoard(model, self.resting, work, done, failed, clients)

    def _forgotten(self, now: float) -> None:
        for client in [each for each, at in self.clients.items() if now - at > HOUR_SECONDS]:
            del self.clients[client]
