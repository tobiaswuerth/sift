from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

from sift.api.collections import Audience, MoveCollections, StoreMoved, StoresMoved
from sift.api.errors import InvalidRequestError
from sift.api.events import Advanced, CollectionStarted, Phase, PhaseDone, PhaseStarted, Reporter
from sift.api.ids import CollectionId
from sift.app.collections import chosen
from sift.app.paths import absolute
from sift.storage.catalog import (
    STORE_SUFFIX,
    Collection,
    known_collections,
    owe_files,
    owed_to,
    paid,
    same_place,
    set_store,
)
from sift.storage.leftovers import tidied
from sift.storage.moving import TRANSFER, Copied, Transfer, held_alone, transferred
from sift.storage.store import read_store, refuse_read_only
from sift.storage.store_files import OPENED_SUFFIXES, sqlite_files_at, store_files_left, unlinked
from sift.storage.writer import sole_writer

MB = 1 << 20
ONE_FILE_REMEDY = "name one collection, or give a folder"
TAKEN_REMEDY = "move it away, or move the collection elsewhere"


@dataclass(frozen=True, slots=True)
class Moving:
    transfer: Transfer = TRANSFER
    unlink: Callable[[Path], None] = unlinked
    repoint: Callable[[Path, CollectionId, Path], None] = set_store


MOVING = Moving()


def _megabytes(count: int) -> int:
    return -(-count // MB)


def _reported(report: Reporter) -> Copied:
    def copied(done: int, total: int) -> None:
        report(Advanced(done // MB) if done else PhaseStarted(Phase.COPY, _megabytes(total)))

    return copied


def _planned(home: Path, request: MoveCollections) -> list[tuple[Collection, Path]]:
    to = absolute(request.to, "to").resolve()
    found = chosen(home, request.names, Audience.PEOPLE)
    if to.name.lower().endswith(STORE_SUFFIX):
        if len(found) != 1:
            raise InvalidRequestError(f"{to} is the file of one collection's store", ONE_FILE_REMEDY, "to")
        return [(found[0], to)]
    return [(one, to / one.store.name) for one in found]


def _taken(new: Path) -> InvalidRequestError:
    return InvalidRequestError(f"{new} exists already", TAKEN_REMEDY, "to")


def _refuse_taken(new: Path) -> None:
    if taken := sqlite_files_at(new):
        raise _taken(taken[0])


def _refused(home: Path, one: Collection, new: Path) -> None:
    refuse_read_only(one.store)
    with read_store(one.store, one.id):
        pass
    others = [other.store for other in known_collections(home) if other.id != one.id]
    if any(same_place(other, new) for other in others):
        raise _taken(new)
    if not any(same_place(new, owed) for owed in owed_to(home, one.id)):
        _refuse_taken(new)


def _carried(home: Path, one: Collection, new: Path, report: Reporter, how: Moving) -> bool:
    with held_alone(one.store) as held:
        tidied(home, one.id, how.unlink)
        _refuse_taken(new)
        owe_files(home, new, one.id)
        copied = transferred(held, one.store, new, _reported(report), how.transfer)
        how.repoint(home, one.id, new)
        return copied


def _moved(home: Path, one: Collection, new: Path, report: Reporter, how: Moving) -> StoreMoved:
    report(CollectionStarted(one.name, str(one.store)))
    with sole_writer(one.store, "a move"):
        try:
            copied = _carried(home, one, new, report, how)
        except BaseException:
            tidied(home, one.id, how.unlink)
            raise
        store_files_left(one.store, how.unlink, OPENED_SUFFIXES)
    if copied:
        report(PhaseDone(_megabytes(new.stat().st_size)))
    left = tuple(str(file) for file in store_files_left(one.store, how.unlink))
    if not left:
        paid(home, one.store)
    return StoreMoved(one.name, str(one.store), str(new), copied=copied, left=left)


def move(home: Path, request: MoveCollections, report: Reporter, how: Moving = MOVING) -> StoresMoved:
    planned = _planned(home, request)
    waiting = [(one, new) for one, new in planned if not same_place(one.store, new)]
    for one, new in waiting:
        _refused(home, one, new)
    moved = tuple(_moved(home, one, new, report, how) for one, new in waiting)
    return StoresMoved(moved, tuple(one.name for one, new in planned if same_place(one.store, new)))
