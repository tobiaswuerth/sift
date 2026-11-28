import json
import threading
from collections.abc import Callable, Sequence
from concurrent.futures import Future, ThreadPoolExecutor
from contextlib import ExitStack, closing
from dataclasses import dataclass, field
from pathlib import Path

from sift.api.errors import StoreUnavailableError
from sift.storage.database import Connection, read_only

MOST_READERS_A_STORE = 4
FEWEST_ROWS_AHEAD = 16
MOST_READERS_AHEAD = 32
WAITED_SECONDS = 600.0
STUCK_AHEAD = "rows were not read within {seconds:.0f} s: reading the store is stuck"
STUCK_AHEAD_REMEDY = "search again; if it sticks again, check the drive of the store"


@dataclass(eq=False, slots=True)
class ReadPool:
    every: list[Connection]
    idle: list[Connection]
    lock: threading.Lock = field(default_factory=threading.Lock)
    left: bool = False

    def taken(self) -> Connection:
        with self.lock:
            return self.idle.pop()

    def given_back(self, connection: Connection) -> None:
        with self.lock:
            if self.left:
                connection.close()
            else:
                self.idle.append(connection)

    def leave(self) -> None:
        with self.lock:
            self.left = True
            for connection in self.every:
                connection.interrupt()
            for connection in self.idle:
                connection.close()
            self.idle.clear()


@dataclass(eq=False, slots=True)
class ReaderAllowance:
    most: int = MOST_READERS_AHEAD
    out: int = 0
    lock: threading.Lock = field(default_factory=threading.Lock)

    def granted(self, count: int) -> bool:
        with self.lock:
            if self.out + count > self.most:
                return False
            self.out += count
            return True

    def given_back(self, count: int) -> None:
        with self.lock:
            self.out -= count


def readers_of(path: Path, count: int) -> ReadPool:
    with ExitStack() as opening:
        every = [opening.enter_context(closing(read_only(path))) for _ in range(count)]
        opening.pop_all()
    return ReadPool(every, list(every))


def ready[T](future: "Future[T]", waited: float, said: str, remedy: str) -> T:
    try:
        return future.result(timeout=waited)
    except TimeoutError:
        raise StoreUnavailableError(said.format(seconds=waited), remedy) from None


def _touched(readers: ReadPool, sql: str, keys: Sequence[object]) -> None:
    connection = readers.taken()
    try:
        connection.execute(sql, (json.dumps(list(keys)),)).fetchall()
    finally:
        readers.given_back(connection)


@dataclass(eq=False, slots=True)
class Ahead:
    path: Path
    parts: int = MOST_READERS_A_STORE
    fewest: int = FEWEST_ROWS_AHEAD
    opened: Callable[[Path, int], ReadPool] = readers_of
    waited: float = WAITED_SECONDS
    allowance: ReaderAllowance | None = None
    held: tuple[ReadPool, ThreadPoolExecutor] | None = None
    lock: threading.Lock = field(default_factory=threading.Lock)

    def touched(self, sql: str, keys: Sequence[object]) -> None:
        held = self._held() if len(keys) >= self.fewest else None
        if held is None:
            return
        readers, pool = held
        size = -(-len(keys) // min(self.parts, len(keys)))
        pending = [pool.submit(_touched, readers, sql, keys[at : at + size]) for at in range(0, len(keys), size)]
        for each in pending:
            ready(each, self.waited, STUCK_AHEAD, STUCK_AHEAD_REMEDY)

    def _held(self) -> tuple[ReadPool, ThreadPoolExecutor] | None:
        with self.lock:
            if self.held is None and (self.allowance is None or self.allowance.granted(self.parts)):
                try:
                    readers = self.opened(self.path, self.parts)
                except BaseException:
                    self._given_back()
                    raise
                self.held = (readers, ThreadPoolExecutor(self.parts, thread_name_prefix="sift-ahead"))
            return self.held

    def close(self) -> None:
        with self.lock:
            held, self.held = self.held, None
        if held is not None:
            readers, pool = held
            try:
                readers.leave()
                pool.shutdown(wait=False, cancel_futures=True)
            finally:
                self._given_back()

    def _given_back(self) -> None:
        if self.allowance is not None:
            self.allowance.given_back(self.parts)
