import itertools
import threading
import time
from collections.abc import Callable, Iterator
from concurrent.futures import Future, ThreadPoolExecutor
from dataclasses import dataclass, field

from sift.api.errors import JobStoppedError
from sift.api.events import Advanced, CollectionStarted, Event, Reporter
from sift.api.jobs import ServedJob
from sift.interfaces.acts.acting import no_job

STOPPED = "the job was stopped: what it wrote so far is kept"
STOPPED_REMEDY = "run it again to go on from there"
UNRUN = "the job was stopped before it began: it wrote nothing"
UNRUN_REMEDY = "run it again to do it"


def _numbers() -> Iterator[int]:
    return itertools.count(1)


def stopped_error() -> JobStoppedError:
    return JobStoppedError(STOPPED, STOPPED_REMEDY)


def unrun_error() -> JobStoppedError:
    return JobStoppedError(UNRUN, UNRUN_REMEDY)


@dataclass(slots=True, eq=False)
class HeldJob:
    number: int
    command: str
    started: float
    stop: threading.Event = field(default_factory=threading.Event)
    running: bool = False
    watched: bool = True
    collection: str | None = None
    done: int | None = None
    future: Future[object] | None = None

    def halt(self) -> None:
        self.stop.set()
        future = self.future
        if future is not None:
            _ = future.cancel()

    def served(self, now: float) -> ServedJob:
        seconds = now - self.started
        return ServedJob(self.number, self.command, self.running, seconds, self.watched, self.collection, self.done)


@dataclass(slots=True, eq=False)
class Jobs:
    clock: Callable[[], float] = time.perf_counter
    lock: threading.RLock = field(default_factory=threading.RLock)
    held: dict[int, HeldJob] = field(default_factory=dict[int, HeldJob])
    numbers: Iterator[int] = field(default_factory=_numbers)

    def queued(self, command: str) -> HeldJob:
        with self.lock:
            job = HeldJob(next(self.numbers), command, self.clock())
            self.held[job.number] = job
            return job

    def ahead(self, job: HeldJob) -> tuple[HeldJob, ...]:
        with self.lock:
            return tuple(other for number, other in sorted(self.held.items()) if number < job.number)

    def submitted(self, writer: ThreadPoolExecutor, job: HeldJob, run: Callable[[], object]) -> Future[object]:
        future = writer.submit(run)
        future.add_done_callback(lambda done: self.ended(job) if done.cancelled() else None)
        job.future = future
        if job.stop.is_set():
            _ = future.cancel()
        return future

    def alive(self, job: HeldJob) -> None:
        if job.stop.is_set():
            raise stopped_error()

    def began(self, job: HeldJob) -> None:
        if job.stop.is_set():
            raise unrun_error()
        job.running = True

    def ended(self, job: HeldJob) -> None:
        with self.lock:
            _ = self.held.pop(job.number, None)

    def reporting(self, job: HeldJob, report: Reporter) -> Reporter:
        def said(event: Event) -> None:
            if job.stop.is_set():
                raise stopped_error()
            if isinstance(event, CollectionStarted):
                job.collection, job.done = event.name, None
            elif isinstance(event, Advanced):
                job.done = event.done
            report(event)

        return said

    def listed(self) -> tuple[ServedJob, ...]:
        with self.lock:
            held = [job for _, job in sorted(self.held.items())]
        return tuple(job.served(self.clock()) for job in held)

    def stopped(self, number: int) -> ServedJob:
        with self.lock:
            job = self.held.get(number)
        if job is None:
            raise no_job(number)
        job.halt()
        return job.served(self.clock())

    def stop_all(self) -> tuple[HeldJob, ...]:
        with self.lock:
            held = tuple(job for job in self.held.values() if not job.stop.is_set())
        for job in held:
            job.halt()
        return held
