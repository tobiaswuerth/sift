import os
import sqlite3
from collections.abc import Callable, Generator, Sequence
from contextlib import closing, contextmanager
from enum import StrEnum
from pathlib import Path
from typing import cast

from sift.api.errors import Problem, StoreUnavailableError
from sift.api.ids import CollectionId, first_row
from sift.domain.codec.shape import SHAPE, Shape
from sift.domain.errors import DamagedError
from sift.storage.database import (
    BUSY_TIMEOUT_SECONDS,
    READ_CACHE,
    Count,
    Reading,
    Value,
    connect,
    first,
    primary_code,
    private_file,
    private_folder,
    read_only,
    reading,
    rows,
    run,
    run_each,
    writing,
)
from sift.storage.keyword_meta import keyword_meta
from sift.storage.layout import LAYOUT
from sift.storage.migrations import (
    Migration,
    migrated,
    only_added,
    readable_version,
    refuse_lacking,
    writable_version,
)
from sift.storage.store_files import delete_logs, delete_store
from sift.storage.unusable import DAMAGED_REMEDY, UNUSABLE, unavailable_if_unusable
from sift.storage.writer import sole_writer

NUMBERED_TABLES = ("documents", "chunks")
MISSING_REMEDY = "connect the drive it lies on, or remove the collection"
BRINGING_UP_TO_DATE = "bringing the store up to date"
LEFT_BY_ADD = """SELECT (SELECT value FROM meta WHERE key = 'collection') = ?
                        AND NOT EXISTS (SELECT 1 FROM documents)"""


SCHEMA_HELD = "SELECT count(*) FROM sqlite_schema"
COLLECTION_HELD = "SELECT value FROM meta WHERE key = 'collection'"
COUNTED = "SELECT count(*) FROM counts"
READ_ONLY = "the store {path} is marked read-only"
READ_ONLY_REMEDY = "remove its read-only mark, then run sift again"


class Whose(StrEnum):
    OF_COLLECTION = "of the collection asked"
    EMPTY = "empty or absent"
    FOREIGN = "of another collection or no store of sift"
    UNREADABLE = "unreadable now"
    FOLDER_GONE = "in a folder that is gone"


def _probe(path: Path, sql: str, parameters: tuple[str, ...], timeout: float) -> tuple[object, ...] | None:
    with closing(read_only(path, timeout, immutable=not Path(f"{path}-wal").exists())) as connection:
        return cast("tuple[object, ...] | None", connection.execute(sql, parameters).fetchone())


def _probed(path: Path, sql: str, parameters: tuple[str, ...] = ()) -> tuple[object, ...] | None:
    try:
        return _probe(path, sql, parameters, BUSY_TIMEOUT_SECONDS)
    except sqlite3.DatabaseError:
        return None


def holds_nothing(path: Path) -> bool:
    return _probed(path, SCHEMA_HELD) == (0,)


def left_by_add(path: Path, collection: CollectionId) -> bool:
    return _probed(path, LEFT_BY_ADD, (str(collection),)) == (1,)


def _looked_at(path: Path, sql: str, timeout: float) -> tuple[object, ...] | Whose | None:
    try:
        return _probe(path, sql, (), timeout)
    except sqlite3.DatabaseError as error:
        return Whose.UNREADABLE if primary_code(error) in UNUSABLE else Whose.FOREIGN


def whose_store(path: Path, collection: CollectionId, timeout: float = BUSY_TIMEOUT_SECONDS) -> Whose:
    if not path.parent.is_dir():
        return Whose.FOLDER_GONE
    if not path.is_file():
        return Whose.EMPTY
    tables = _looked_at(path, SCHEMA_HELD, timeout)
    if isinstance(tables, Whose):
        return tables
    if tables == (0,):
        return Whose.EMPTY
    held = _looked_at(path, COLLECTION_HELD, timeout)
    if isinstance(held, Whose):
        return held
    return Whose.OF_COLLECTION if held == (str(collection),) else Whose.FOREIGN


def _made(path: Path, collection: CollectionId, layout: Sequence[Migration], shape: Shape) -> None:
    connection = connect(path, create=False)
    try:
        with writing(connection) as transaction:
            migrated(transaction, layout, path)
            start = first_row(collection)
            run_each(
                transaction,
                "INSERT INTO meta(key, value) VALUES (?, ?)",
                [("collection", str(collection)), *keyword_meta(transaction, shape, start)],
            )
            run_each(
                transaction,
                "INSERT INTO sqlite_sequence(name, seq) VALUES (?, ?)",
                [(table, start) for table in NUMBERED_TABLES],
            )
            run(transaction, "UPDATE counts SET places = ?", (start,))
    finally:
        connection.close()


def create_store(
    path: Path, collection: CollectionId, layout: Sequence[Migration] = LAYOUT, shape: Shape = SHAPE
) -> None:
    private_folder(path.parent)
    private_file(path)
    try:
        delete_logs(path)
        _made(path, collection, layout, shape)
    except BaseException:
        delete_store(path)
        raise


def _verified(transaction: Reading, path: Path, collection: CollectionId, layout: Sequence[Migration]) -> int:
    found = readable_version(transaction, len(layout), path)
    if found == 0:
        raise StoreUnavailableError(f"{path} is no store of sift", DAMAGED_REMEDY, code=Problem.STORE_DAMAGED)
    refuse_lacking(transaction, layout, path)
    held = first(transaction, Value, COLLECTION_HELD)
    if held is None or held.value != str(collection):
        owner = "no collection" if held is None else f"collection {held.value}"
        said = f"{path} is the store of {owner}, not of collection {collection}"
        raise StoreUnavailableError(said, DAMAGED_REMEDY, code=Problem.STORE_DAMAGED)
    (counted,) = rows(transaction, Count, COUNTED)
    if counted.n != 1:
        raise DamagedError("it lacks its counts")
    return found


def marked_read_only(path: Path) -> bool:
    return path.is_file() and not os.access(path, os.W_OK)


def refuse_read_only(path: Path) -> None:
    if marked_read_only(path):
        raise StoreUnavailableError(READ_ONLY.format(path=path), READ_ONLY_REMEDY)


def _writable(path: Path) -> sqlite3.Connection:
    refuse_read_only(path)
    return connect(path, create=False)


def _opened(path: Path, opener: Callable[[Path], sqlite3.Connection]) -> sqlite3.Connection:
    if not path.is_file():
        raise StoreUnavailableError(f"the store is missing: {path}", MISSING_REMEDY, code=Problem.STORE_MISSING)
    with unavailable_if_unusable(path):
        return opener(path)


@contextmanager
def _closed_if_failed(connection: sqlite3.Connection) -> Generator[None]:
    try:
        yield
    except BaseException:
        connection.close()
        raise


def open_store(path: Path, collection: CollectionId, layout: Sequence[Migration] = LAYOUT) -> sqlite3.Connection:
    connection = _opened(path, _writable)
    with unavailable_if_unusable(path), _closed_if_failed(connection):
        with reading(connection) as transaction:
            found = _verified(transaction, path, collection, layout)
            writable_version(transaction, len(layout), path)
        if found < len(layout):
            with writing(connection) as transaction:
                migrated(transaction, layout, path)
    return connection


def _read_only_store(
    path: Path, collection: CollectionId, layout: Sequence[Migration]
) -> tuple[sqlite3.Connection, int]:
    connection = _opened(path, read_only)
    with unavailable_if_unusable(path), _closed_if_failed(connection):
        connection.execute(READ_CACHE)
        with reading(connection) as transaction:
            return connection, _verified(transaction, path, collection, layout)


def _for_reading(path: Path, collection: CollectionId, layout: Sequence[Migration] = LAYOUT) -> sqlite3.Connection:
    connection, found = _read_only_store(path, collection, layout)
    if found >= len(layout) or (marked_read_only(path) and only_added(layout, found)):
        return connection
    connection.close()
    with sole_writer(path, BRINGING_UP_TO_DATE), closing(open_store(path, collection, layout)):
        pass
    connection, _ = _read_only_store(path, collection, layout)
    return connection


@contextmanager
def connected(path: Path, collection: CollectionId) -> Generator[sqlite3.Connection]:
    with unavailable_if_unusable(path), closing(open_store(path, collection)) as connection:
        yield connection


@contextmanager
def read_connected(
    path: Path, collection: CollectionId, layout: Sequence[Migration] = LAYOUT
) -> Generator[sqlite3.Connection]:
    with unavailable_if_unusable(path), closing(_for_reading(path, collection, layout)) as connection:
        yield connection


@contextmanager
def read_store(path: Path, collection: CollectionId, layout: Sequence[Migration] = LAYOUT) -> Generator[Reading]:
    with read_connected(path, collection, layout) as connection, reading(connection) as transaction:
        yield transaction
