import gc
import os
import socket
import struct
import threading
from collections.abc import Callable
from multiprocessing.connection import Connection
from multiprocessing.synchronize import Barrier
from multiprocessing.util import Finalize
from pathlib import Path
from typing import NoReturn, final, override

from sift.domain.text.documents import Again, Outcome, Refused
from sift.ingest.files import Identity
from sift.ingest.readers import ToRead
from tests.waits import WAITED

CRASHED_EXIT = 3
FAILED_EXIT = 1
LARGE = 10_000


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
