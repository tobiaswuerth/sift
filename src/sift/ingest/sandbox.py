import logging
import multiprocessing
import multiprocessing.connection
import os
import pickle
import queue
import signal
import sys
import threading
import time
import traceback
from collections.abc import Callable, Generator, Iterable, Iterator
from contextlib import AbstractContextManager, contextmanager, nullcontext, suppress
from dataclasses import dataclass, field
from enum import Enum
from functools import partial
from multiprocessing.process import BaseProcess
from typing import Protocol, cast

from sift.domain.text.documents import Again, Outcome, Refused, stopped
from sift.ingest.feed import BeingRead, Feed, FileTask
from sift.ingest.pictured import Pictured, ToPicture
from sift.ingest.pictures import picture
from sift.ingest.readers import ReadOne, ToRead, reading_files

type Reply[B] = tuple[int, B | Refused]
type Answering[A, B] = Callable[[Iterable[A]], Iterator[Reply[B] | Lull]]
type OpenRead[A, B] = Callable[[], AbstractContextManager[Callable[[A], B]]]
type OpenReadOne = Callable[[], AbstractContextManager[ReadOne]]
type FileReading = Answering[ToRead, Outcome]
type OpenReading = Callable[[], AbstractContextManager[FileReading]]
type Picturing = Answering[ToPicture, Pictured]
type OpenPicturing = Callable[[], AbstractContextManager[Picturing]]
type Heard = tuple[int, object]

ENDED = "its reader ended the process it ran in"
READY = "ready"
BEGAN = "began"
ORPHANED = 4
MOST_WORKERS = 30
HEARD_SECONDS = 1.0


class ReaderFailedError(Exception):
    pass


class Lull(Enum):
    NOTHING_READY = "no reader has an answer ready"
    NOTHING_HEARD = "no reader said anything while the readers were waited for"


class _Channel(Protocol):
    def send(self, obj: object) -> None: ...

    def send_bytes(self, buf: bytes) -> None: ...

    def recv(self) -> object: ...

    def close(self) -> None: ...


@dataclass(frozen=True, slots=True)
class Patience:
    base_seconds: float = 600.0
    again_base_seconds: float = 120.0
    bytes_a_second: float = 100_000.0
    start_seconds: float = 120.0
    stop_seconds: float = 10.0

    def seconds(self, size: int, *, again: bool = False) -> float:
        return (self.again_base_seconds if again else self.base_seconds) + size / self.bytes_a_second


PATIENCE = Patience()


@dataclass(frozen=True, slots=True)
class Room:
    most_answer_bytes: int = 2 << 30
    most_reading_bytes: int = 64 << 20


ROOM = Room()


@dataclass(frozen=True, slots=True)
class _Raised:
    error: str


@dataclass(frozen=True, slots=True)
class _Task[A]:
    at: int
    asked: A
    deadline: float
    passed: int | None


def came_to_no_end(seconds: float, again_seconds: float) -> Refused:
    return stopped(
        f"its reader came to no end in {seconds:,.0f} seconds, nor in {again_seconds:,.0f} seconds when tried again"
    )


def out_of_memory() -> Refused:
    return stopped("its reader ran out of memory")


def reader_failed(traceback_text: str) -> Refused:
    return stopped(f"sift failed reading it ({traceback_text.strip().rsplit('\n', 1)[-1]}); the log holds the details")


def too_large_an_answer(size: int, most: int) -> Refused:
    return Refused(f"read, it comes to {size:,} bytes, more than the {most:,} sift takes from one file", Again.NEVER)


def usable_cpus() -> int:
    found = (
        os.process_cpu_count()
        if sys.version_info >= (3, 13)
        else len(os.sched_getaffinity(0))
        if sys.platform == "linux"
        else os.cpu_count()
    )
    return found or 1


def reader_processes(most: int, cpus: int | None) -> int:
    return min(most, max(1, (cpus or 2) - 1))


def answered[B](answers: Iterable[Reply[B] | Lull]) -> Iterator[Reply[B]]:
    return (each for each in answers if not isinstance(each, Lull))


def _message(channel: _Channel) -> object:
    try:
        return channel.recv()
    except (EOFError, OSError):
        return None


def ends_with(parent: int, end: Callable[[int], object] = os._exit) -> None:
    multiprocessing.connection.wait([parent])
    end(ORPHANED)


def _pickled(outcome: object, most: int) -> bytes:
    held = pickle.dumps(outcome, pickle.HIGHEST_PROTOCOL)
    return held if len(held) <= most else pickle.dumps(too_large_an_answer(len(held), most), pickle.HIGHEST_PROTOCOL)


def plainly[A, B](read: Callable[[A], B]) -> OpenRead[A, B]:
    return partial(nullcontext, read)


def _answered[A, B](asked: _Channel, answers: _Channel, read: Callable[[A], B], most: int) -> None:
    answers.send(READY)
    while (each := _message(asked)) is not None:
        answers.send(BEGAN)
        try:
            outcome: B | Refused = read(cast("A", each))
        except MemoryError:
            outcome = out_of_memory()
        except Exception:
            answers.send(_Raised(traceback.format_exc()))
            raise
        answers.send_bytes(_pickled(outcome, most))


def _serve[A, B](asked: _Channel, answers: _Channel, opened: OpenRead[A, B], most: int) -> None:
    _ = signal.signal(signal.SIGINT, signal.SIG_IGN)
    parent = cast("BaseProcess", multiprocessing.parent_process())
    threading.Thread(target=ends_with, args=(parent.sentinel,), daemon=True).start()
    with opened() as read:
        _answered(asked, answers, read, most)


@dataclass(frozen=True, slots=True)
class _Greeting:
    said: threading.Event = field(default_factory=threading.Event)
    settled: threading.Event = field(default_factory=threading.Event)


def _listened(number: int, channel: _Channel, greeting: _Greeting, heard: "queue.Queue[Heard]") -> None:
    try:
        while (message := _message(channel)) is not None:
            if message == READY:
                greeting.said.set()
                greeting.settled.set()
            else:
                heard.put((number, message))
    finally:
        greeting.settled.set()
        heard.put((number, None))


@dataclass(slots=True)
class _Worker[A]:
    number: int
    process: BaseProcess
    asked: _Channel
    answers: _Channel
    greeting: _Greeting
    listener: threading.Thread
    task: _Task[A] | None = None
    began: bool = False


def _let_go[A](worker: _Worker[A]) -> None:
    worker.asked.close()
    if worker.task is not None or not worker.greeting.said.is_set():
        worker.process.kill()


def _joined[A](worker: _Worker[A], seconds: float) -> None:
    worker.process.join(seconds)
    if worker.process.is_alive():
        worker.process.kill()
        worker.process.join(seconds)
    worker.listener.join(seconds)
    worker.answers.close()


def _settled(greeting: _Greeting, deadline: float, clock: Callable[[], float]) -> bool:
    while not greeting.settled.wait(min(HEARD_SECONDS, max(0.0, deadline - clock()))):
        if clock() >= deadline:
            return False
    return True


def _next_heard(heard: "queue.Queue[Heard]", seconds: float) -> Heard | None:
    try:
        return heard.get(timeout=seconds)
    except queue.Empty:
        return None


def _being_read[A: FileTask](workers: Iterable[_Worker[A]]) -> list[BeingRead]:
    return [BeingRead(task.asked.size, task.passed) for each in workers if (task := each.task) is not None]


@dataclass(slots=True)
class _Pool[A: FileTask, B]:
    opened: OpenRead[A, B]
    patience: Patience
    most: int
    room: Room
    clock: Callable[[], float]
    workers: dict[int, _Worker[A]] = field(default_factory=dict[int, _Worker[A]])
    heard: "queue.Queue[Heard]" = field(default_factory=queue.Queue[Heard])
    made: int = 0

    def _started(self, count: int) -> None:
        context = multiprocessing.get_context("spawn")
        started: list[_Worker[A]] = []
        for _ in range(count):
            asked_there, asked = context.Pipe(duplex=False)
            answers, answers_there = context.Pipe(duplex=False)
            arguments = (asked_there, answers_there, self.opened, self.room.most_answer_bytes)
            process = context.Process(target=_serve, args=arguments, daemon=True)
            process.start()
            asked_there.close()
            answers_there.close()
            self.made += 1
            greeting = _Greeting()
            listener = threading.Thread(target=_listened, args=(self.made, answers, greeting, self.heard), daemon=True)
            listener.start()
            worker: _Worker[A] = _Worker(self.made, process, asked, answers, greeting, listener)
            self.workers[self.made] = worker
            started.append(worker)
        deadline = self.clock() + self.patience.start_seconds
        for worker in started:
            if not _settled(worker.greeting, deadline, self.clock):
                raise ReaderFailedError(f"a reader process did not start in {self.patience.start_seconds:,.0f} seconds")
            if not worker.greeting.said.is_set():
                worker.process.join(self.patience.stop_seconds)
                raise ReaderFailedError(f"a reader process ended as it started, exit code {worker.process.exitcode}")

    def _busy(self) -> int:
        return sum(worker.task is not None for worker in self.workers.values())

    def _dropped(self, worker: _Worker[A]) -> None:
        _ = self.workers.pop(worker.number)
        _let_go(worker)
        _joined(worker, self.patience.stop_seconds)

    def _given(self, feed: Feed[A]) -> None:
        for worker in [each for each in self.workers.values() if each.task is None]:
            if (given := feed.given(_being_read(self.workers.values()), self.room.most_reading_bytes)) is None:
                return
            at, asked, passed = given
            deadline = self.clock() + self.patience.seconds(asked.size, again=at in feed.hung)
            worker.task = _Task(at, asked, deadline, passed)
            worker.began = False
            with suppress(OSError):
                worker.asked.send(asked)

    def _overdue(self, feed: Feed[A]) -> Iterator[Reply[B]]:
        now = self.clock()
        for worker in list(self.workers.values()):
            if (task := worker.task) is not None and now >= task.deadline:
                self._dropped(worker)
                if not feed.behind(task.at, task.asked):
                    size = task.asked.size
                    yield task.at, came_to_no_end(self.patience.seconds(size), self.patience.seconds(size, again=True))

    def _ended(self, worker: _Worker[A], feed: Feed[A]) -> Reply[B] | None:
        task, began = worker.task, worker.began
        self._dropped(worker)
        if task is None:
            return None
        if not began:
            if not feed.back(task.at, task.asked):
                raise ReaderFailedError(f"reader processes ended twice before they began reading {task.asked.path}")
            return None
        return task.at, stopped(ENDED)

    def _answer(self, number: int, message: object, feed: Feed[A]) -> Reply[B] | None:
        worker = self.workers.get(number)
        if worker is None:
            return None
        if message is None:
            return self._ended(worker, feed)
        task = cast("_Task[A]", worker.task)
        if message == BEGAN:
            worker.began = True
            return None
        if isinstance(message, _Raised):
            worker.task = None
            self._dropped(worker)
            logging.getLogger(__name__).error("reading %s raised an error:\n%s", task.asked.path, message.error)
            return task.at, reader_failed(message.error)
        worker.task = None
        return task.at, cast("B", message)

    def _waited(self) -> float:
        nearest = min(task.deadline for worker in self.workers.values() if (task := worker.task) is not None)
        return min(HEARD_SECONDS, max(0.0, nearest - self.clock()))

    def files(self, asked: Iterable[A]) -> Iterator[Reply[B] | Lull]:
        feed = Feed(enumerate(asked))
        while self._busy() or feed.ahead(1):
            reading = _being_read(self.workers.values())
            fitting = feed.together(reading, self.most - len(reading), self.room.most_reading_bytes)
            if (wanted := len(reading) + fitting - len(self.workers)) > 0:
                self._started(wanted)
            self._given(feed)
            if self.heard.empty():
                yield Lull.NOTHING_READY
            if (heard := _next_heard(self.heard, self._waited())) is None:
                yield from self._overdue(feed)
                yield Lull.NOTHING_HEARD
            elif (answer := self._answer(*heard, feed)) is not None:
                yield answer

    def ended(self) -> None:
        workers = list(self.workers.values())
        self.workers.clear()
        for worker in workers:
            _let_go(worker)
        for worker in workers:
            _joined(worker, self.patience.stop_seconds)


@contextmanager
def _sandboxed[A: FileTask, B](
    opened: OpenRead[A, B], patience: Patience, workers: int, clock: Callable[[], float], room: Room
) -> Generator[Answering[A, B]]:
    if workers < 1:
        raise ValueError(f"a sandbox of {workers} reader processes reads nothing: give it one at least")
    pool = _Pool(opened, patience, reader_processes(workers, usable_cpus()), room, clock)
    try:
        yield pool.files
    finally:
        pool.ended()


def sandboxed(
    opened: OpenReadOne = reading_files,
    patience: Patience = PATIENCE,
    workers: int = MOST_WORKERS,
    clock: Callable[[], float] = time.perf_counter,
    room: Room = ROOM,
) -> AbstractContextManager[FileReading]:
    return _sandboxed(opened, patience, workers, clock, room)


def picturing(
    patience: Patience = PATIENCE, clock: Callable[[], float] = time.perf_counter
) -> AbstractContextManager[Picturing]:
    return _sandboxed(plainly(picture), patience, 1, clock, ROOM)
