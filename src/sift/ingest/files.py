import os
import stat
import sys
from collections.abc import Generator, Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from functools import partial
from pathlib import Path
from typing import BinaryIO

PIECE_BYTES = 64 << 10
CHANGED = "changed while it was indexed; it is read again at the next index"


class ChangedError(OSError):
    pass


@dataclass(frozen=True, slots=True)
class Identity:
    device: int
    inode: int


def identity_at(path: Path) -> Identity:
    found = path.stat()
    return Identity(found.st_dev, found.st_ino)


def own_identity_at(path: Path) -> Identity:
    found = path.stat(follow_symlinks=False)
    return Identity(found.st_dev, found.st_ino)


def _same(path: Path, wanted: Identity) -> bool:
    try:
        return own_identity_at(path) == wanted
    except OSError:
        return False


@dataclass(slots=True)
class Listings:
    held: dict[Path, tuple[frozenset[str], tuple[str, ...]]] = field(default_factory=dict)

    def _listed(self, folder: Path) -> tuple[frozenset[str], tuple[str, ...]]:
        if folder not in self.held:
            try:
                names = tuple(entry.name for entry in folder.iterdir())
            except OSError:
                names = ()
            self.held[folder] = (frozenset(names), names)
        return self.held[folder]

    def _entry(self, folder: Path, part: str) -> str:
        known, names = self._listed(folder)
        if part in known:
            return part
        try:
            wanted = own_identity_at(folder / part)
        except (OSError, ValueError):
            return part
        return next((name for name in names if _same(folder / name, wanted)), part)

    def listed_as(self, root: Path, relative: str) -> str:
        named, folder = list[str](), root
        for part in relative.split("/"):
            listed = self._entry(folder, part)
            named.append(listed)
            folder /= listed
        return "/".join(named)


def _reading() -> int:
    return os.O_RDONLY | (os.O_BINARY if sys.platform == "win32" else os.O_NONBLOCK)


def _changed(found: os.stat_result, scanned: Identity | None) -> bool:
    return not stat.S_ISREG(found.st_mode) or (scanned is not None and Identity(found.st_dev, found.st_ino) != scanned)


def _unchanged(held: int, scanned: Identity | None) -> int:
    if _changed(os.fstat(held), scanned):
        raise ChangedError(CHANGED)
    return held


def _file(held: int, scanned: Identity | None, *, buffered: bool) -> BinaryIO:
    try:
        return os.fdopen(_unchanged(held, scanned), "rb", buffering=-1 if buffered else 0)
    except BaseException:
        os.close(held)
        raise


@contextmanager
def opened(path: Path, scanned: Identity | None, *, buffered: bool = True) -> Generator[BinaryIO]:
    with _file(os.open(path, _reading()), scanned, buffered=buffered) as raw:
        yield raw


def read_in_pieces(raw: BinaryIO) -> Iterator[bytes]:
    return iter(partial(raw.read, PIECE_BYTES), b"")


@contextmanager
def pieces_of(path: Path, scanned: Identity | None) -> Generator[Iterator[bytes]]:
    with opened(path, scanned, buffered=False) as raw:
        yield read_in_pieces(raw)


def at_most(path: Path, most: int, scanned: Identity | None) -> bytes:
    read: list[bytes] = []
    left = most + 1
    with opened(path, scanned, buffered=False) as raw:
        while left and (part := raw.read(min(left, PIECE_BYTES))):
            read.append(part)
            left -= len(part)
    return b"".join(read)
