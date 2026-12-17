import asyncio
import gc
import os
import signal
import socket
import struct
import threading
from collections.abc import Callable, Generator
from contextlib import AbstractContextManager, contextmanager
from dataclasses import dataclass
from functools import partial
from multiprocessing.connection import Connection
from multiprocessing.synchronize import Barrier, Event
from multiprocessing.util import Finalize
from pathlib import Path
from typing import NoReturn, final, override

from sift.domain.text.documents import Again, Convert, Outcome, Refused
from sift.ingest import converter
from sift.ingest.files import Identity
from sift.ingest.readers import ReadOne, ToRead
from tests.waits import WAITED

CRASHED_EXIT = 3
FAILED_EXIT = 1
LARGE = 10_000
BESIDE_SECONDS = 2.0


def echoed(asked: ToRead) -> Outcome:
    return Refused(asked.path.name, Again.NEVER)


def _cut_short() -> NoReturn:
    held: list[object] = gc.get_objects()
    (answers,) = [each for each in held if isinstance(each, Connection) and each.writable]
    _ = os.write(answers.fileno(), struct.pack("!i", 1 << 20) + b"\x80\x05 cut short")
    os._exit(CRASHED_EXIT)


def misbehaving(asked: ToRead) -> Outcome:
    match asked.path.stem:
        case "crash":
            os._exit(CRASHED_EXIT)
        case "exit1":
            os._exit(FAILED_EXIT)
        case "hang":
            _ = threading.Event().wait()
        case "raise":
            raise ValueError("a reader's bug")
        case "balloon":
            raise MemoryError
        case "linger":
            threading.Thread(target=threading.Event().wait).start()
            raise ValueError("a reader's bug, its thread left running")
        case "cut":
            _cut_short()
        case "large":
            return Refused("x" * LARGE, Again.NEVER)
        case _:
            pass
    return echoed(asked)


def pid_or_hang(asked: ToRead) -> Outcome:
    if asked.path.stem == "hang":
        _ = threading.Event().wait()
    return Refused(str(os.getpid()), Again.NEVER)


def hanging_once(folder: Path, asked: ToRead) -> Outcome:
    tried = folder / asked.path.name
    if asked.path.stem.startswith("hang") and not tried.exists():
        tried.touch()
        _ = threading.Event().wait()
    return echoed(asked)


def alone_or_hanging_once(folder: Path, beside: Event, asked: ToRead) -> Outcome:
    match asked.path.stem:
        case "alone":
            return Refused("read beside another", Again.NEVER) if beside.wait(BESIDE_SECONDS) else echoed(asked)
        case "hang":
            answer = hanging_once(folder, asked)
            beside.set()
            return answer
        case _:
            return echoed(asked)


def held(asked: ToRead) -> Outcome:
    with socket.create_connection(("127.0.0.1", asked.size)) as connection:
        connection.sendall(b"%d\n" % os.getpid())
        _ = threading.Event().wait()
    return echoed(asked)


def echoed_after(_unpickled: object, asked: ToRead) -> Outcome:
    return echoed(asked)


@final
class EndsWhenUnpickled:
    @override
    def __reduce__(self) -> tuple[Callable[[int], NoReturn], tuple[int]]:
        return os._exit, (CRASHED_EXIT,)


@final
class IdentityEndingWhenUnpickled(Identity):
    @override
    def __reduce__(self) -> tuple[Callable[[int], NoReturn], tuple[int]]:
        return os._exit, (CRASHED_EXIT,)


def _identity_ending_on_odd_tries(folder: Path) -> Identity:
    tries = len(list(folder.iterdir())) + 1
    (folder / str(tries)).touch()
    if tries % 2:
        os._exit(CRASHED_EXIT)
    return Identity(1, 1)


@final
@dataclass(frozen=True)
class IdentityEndingOnOddTries(Identity):
    folder: Path

    @override
    def __reduce__(self) -> tuple[Callable[[Path], Identity], tuple[Path]]:
        return _identity_ending_on_odd_tries, (self.folder,)


@final
class StuckWhenUnpickled:
    def __init__(self, wait: Callable[[], bool]) -> None:
        self.wait = wait

    @override
    def __reduce__(self) -> tuple[Callable[[], bool], tuple[()]]:
        return self.wait, ()


def _crossed(barrier: Barrier, folder: Path) -> None:
    _ = barrier.wait(WAITED)
    (folder / str(os.getpid())).touch()


def _crossing_as_it_ends(barrier: Barrier, folder: Path) -> None:
    _ = Finalize(None, _crossed, (barrier, folder), exitpriority=0)


@final
class CrossesAsItEnds:
    def __init__(self, barrier: Barrier, folder: Path) -> None:
        self.barrier = barrier
        self.folder = folder

    @override
    def __reduce__(self) -> tuple[Callable[[Barrier, Path], None], tuple[Barrier, Path]]:
        return _crossing_as_it_ends, (self.barrier, self.folder)


def _noted_closed(loop: asyncio.AbstractEventLoop, note: Path) -> None:
    _ = note.write_text("closed" if loop.is_closed() else "open")


def noted_loop(folder: Path) -> asyncio.AbstractEventLoop:
    loop = asyncio.new_event_loop()
    _ = Finalize(None, _noted_closed, (loop, folder / f"{os.getpid()}.{id(loop)}"), exitpriority=0)
    return loop


def unloadable() -> AbstractContextManager[Convert]:
    raise ImportError("DLL load failed while importing the converter")


def loaded_noted(folder: Path) -> AbstractContextManager[Convert]:
    (folder / str(os.getpid())).touch()
    return converter.converting()


def _said(what: str, _asked: ToRead) -> Outcome:
    return Refused(what, Again.NEVER)


@contextmanager
def noting_interrupts() -> Generator[ReadOne]:
    yield partial(_said, str(signal.getsignal(signal.SIGINT) == signal.SIG_IGN))


def _converted_then_raised(convert: Convert, asked: ToRead) -> Outcome:
    _ = convert(asked.path.read_bytes(), asked.path.name)
    raise ValueError("a reader's bug after converting")


@contextmanager
def converting_then_failing(folder: Path) -> Generator[ReadOne]:
    with converter.converting(partial(noted_loop, folder)) as convert:
        yield partial(_converted_then_raised, convert)


class RustPanicError(Exception):
    pass


def rust_panicking(_raw: bytes, _name: str) -> NoReturn:
    raise RustPanicError("rust future panicked: index out of bounds")


@contextmanager
def converting_rust_panicking() -> Generator[Convert]:
    yield partial(converter.converted, extract=rust_panicking)
