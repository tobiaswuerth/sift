import os
import sqlite3
from collections.abc import Callable
from pathlib import Path

from sift.storage.catalog import Collection, collections
from sift.storage.database import reading


def folder(tmp_path: Path, name: str) -> Path:
    path = tmp_path / name
    path.mkdir(parents=True, exist_ok=True)
    return path


def known(catalog: sqlite3.Connection, home: Path) -> tuple[Collection, ...]:
    with reading(catalog) as transaction:
        return collections(transaction, home)


def stand_in_folder(tmp_path: Path, given: list[int]) -> Callable[[Path], int]:
    def opened_folder(_folder: Path) -> int:
        given.append(os.open(tmp_path / "stand-in", os.O_RDWR | os.O_CREAT))
        return given[-1]

    return opened_folder
