import json
import os
import shutil
import stat
import subprocess
import sys
from collections.abc import Callable, Generator, Iterator, Mapping, Sequence
from contextlib import AbstractContextManager, contextmanager
from itertools import islice
from pathlib import Path
from types import MappingProxyType

import pytest

from sift.domain.text.records import SkippedLine
from sift.ingest.files import Identity
from sift.ingest.records import lines_of

TORN = "the drive went away"
PRIVILEGE_NOT_HELD = 1314


def write(path: Path, text: str = "x") -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    return path


def moved_folder(folder: Path, to: Path) -> Path:
    shutil.copytree(folder, to)
    shutil.rmtree(folder)
    return to


def jsonl(records: Sequence[Mapping[str, object]]) -> str:
    return "".join(json.dumps(each) + "\n" for each in records)


def torn_lines(path: Path, most: int, scanned: Identity | None) -> Iterator[tuple[int, str | SkippedLine]]:
    yield from islice(lines_of(path, most, scanned), 2)
    raise OSError(5, TORN)


def _unprivileged(refused: OSError) -> bool:
    return sys.platform == "win32" and refused.winerror == PRIVILEGE_NOT_HELD


def linked(link: Path, target: str, *, folder: bool = False) -> None:
    try:
        link.symlink_to(target, target_is_directory=folder)
    except OSError as refused:
        if os.environ.get("CI") or not _unprivileged(refused):
            raise
        pytest.skip(f"this system makes no symbolic links: {refused}")


def junction(link: Path, target: Path) -> None:
    command = shutil.which("cmd")
    assert command is not None
    _ = subprocess.run([command, "/c", "mklink", "/J", str(link), str(target)], check=True, capture_output=True)


@contextmanager
def _held_open(path: Path) -> Generator[None]:
    with path.open("rb"):
        yield


@contextmanager
def _in_a_read_only_folder(path: Path) -> Generator[None]:
    path.parent.chmod(stat.S_IRUSR | stat.S_IXUSR)
    try:
        yield
    finally:
        path.parent.chmod(stat.S_IRWXU)


UNDELETABLE: Mapping[str, Callable[[Path], AbstractContextManager[None]]] = MappingProxyType({"win32": _held_open})


def undeletable(path: Path) -> AbstractContextManager[None]:
    return UNDELETABLE.get(sys.platform, _in_a_read_only_folder)(path)
