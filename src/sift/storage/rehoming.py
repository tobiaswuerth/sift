import os
from collections.abc import Callable
from pathlib import Path, PurePath
from typing import NamedTuple

from sift.storage.database import Count, Reading, Writing, first, rows, run, run_each

HOME = """CREATE TABLE home(
    id INTEGER PRIMARY KEY CHECK (id = 1),
    path TEXT NOT NULL
) STRICT"""
HELD = "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'home'"
RECORDED = "SELECT path FROM home"
RECORD = "INSERT OR REPLACE INTO home(id, path) VALUES (1, ?)"
STORES = "SELECT store FROM collections"
STORES_MOVED = "UPDATE OR IGNORE collections SET store = ? WHERE store = ?"
FOLDERS = "SELECT folder FROM collections"
FOLDERS_MOVED = "UPDATE collections SET folder = ? WHERE folder = ?"
LEFTOVERS = "SELECT store FROM leftovers"
LEFTOVERS_MOVED = "UPDATE OR IGNORE leftovers SET store = ? WHERE store = ?"


class _Recorded(NamedTuple):
    path: str


class _PathHeld(NamedTuple):
    path: str


def _folded(path: PurePath, fold: Callable[[str], str]) -> tuple[str, ...]:
    return tuple(map(fold, path.parts))


def rehomed[P: PurePath](path: P, recorded: P, home: P, fold: Callable[[str], str] = os.path.normcase) -> P:
    old = _folded(recorded, fold)
    if old == _folded(home, fold) or _folded(path, fold)[: len(old)] != old:
        return path
    return home.joinpath(*path.parts[len(old) :])


def home_recorded(transaction: Reading) -> Path | None:
    (held,) = rows(transaction, Count, HELD)
    found = first(transaction, _Recorded, RECORDED) if held.n else None
    return None if found is None else Path(found.path)


def settled(transaction: Reading, home: Path) -> bool:
    return home_recorded(transaction) == home


def _moves(transaction: Writing, sql: str, recorded: Path, home: Path) -> list[tuple[str, str]]:
    held = (each.path for each in rows(transaction, _PathHeld, sql))
    return [(moved, path) for path in held if (moved := str(rehomed(Path(path), recorded, home))) != str(Path(path))]


def rehome(transaction: Writing, home: Path) -> None:
    recorded = home_recorded(transaction) or home
    run_each(transaction, STORES_MOVED, _moves(transaction, STORES, recorded, home))
    run_each(transaction, LEFTOVERS_MOVED, _moves(transaction, LEFTOVERS, recorded, home))
    run_each(transaction, FOLDERS_MOVED, _moves(transaction, FOLDERS, recorded, home))
    run(transaction, RECORD, (str(home),))
