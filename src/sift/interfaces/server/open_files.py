import sys
from typing import NamedTuple, Protocol

from sift.late import late

MOST_OPEN_FILES = 10_240


class FileLimits(Protocol):
    RLIMIT_NOFILE: int
    RLIM_INFINITY: int

    def getrlimit(self, resource: int, /) -> tuple[int, int]: ...
    def setrlimit(self, resource: int, limits: tuple[int, int], /) -> None: ...


class OpenFiles(NamedTuple):
    soft: int
    hard: int


def system_limits() -> FileLimits | None:
    return None if sys.platform == "win32" else late("resource", FileLimits)


def raised(found: OpenFiles, wanted: int, unlimited: int) -> OpenFiles:
    room = wanted if found.hard == unlimited else min(wanted, found.hard)
    return found if found.soft == unlimited or found.soft >= room else OpenFiles(room, found.hard)


def raise_open_files(limits: FileLimits | None, wanted: int = MOST_OPEN_FILES) -> None:
    if limits is None:
        return
    found = OpenFiles(*limits.getrlimit(limits.RLIMIT_NOFILE))
    made = raised(found, wanted, limits.RLIM_INFINITY)
    if made != found:
        limits.setrlimit(limits.RLIMIT_NOFILE, made)


def raise_own_open_files() -> None:
    raise_open_files(system_limits())


def open_files_kept() -> None:
    return None
