import contextlib
import os
import sqlite3
from collections.abc import Callable, Generator
from pathlib import Path

from sift.api.ids import CollectionId
from sift.storage.catalog import Collection, collections
from sift.storage.database import reading


def folder(tmp_path: Path, name: str) -> Path:
    path = tmp_path / name
    path.mkdir(parents=True, exist_ok=True)
    return path


def known(catalog: sqlite3.Connection, home: Path) -> tuple[Collection, ...]:
    with reading(catalog) as transaction:
        return collections(transaction, home)


@contextlib.contextmanager
def held_exclusively(path: Path, collection: CollectionId) -> Generator[None]:
    with contextlib.closing(sqlite3.connect(path, isolation_level=None)) as holder:
        holder.execute("CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT) STRICT")
        holder.execute("INSERT INTO meta(key, value) VALUES ('collection', ?)", (str(collection),))
        Path(f"{path}-wal").touch()
        holder.execute("BEGIN EXCLUSIVE")
        yield


def foreign_database(path: Path) -> None:
    with contextlib.closing(sqlite3.connect(path)) as other:
        other.execute("CREATE TABLE mine(x INTEGER)")
        other.commit()


def empty_database(path: Path) -> None:
    with contextlib.closing(sqlite3.connect(path)) as other:
        other.execute("PRAGMA user_version = 3")


def stand_in_folder(tmp_path: Path, given: list[int]) -> Callable[[Path], int]:
    def opened_folder(_folder: Path) -> int:
        given.append(os.open(tmp_path / "stand-in", os.O_RDWR | os.O_CREAT))
        return given[-1]

    return opened_folder
