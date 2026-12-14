import json
from collections.abc import Sequence
from contextlib import closing
from dataclasses import dataclass
from pathlib import Path
from typing import NamedTuple, cast

from sift.api.collections import Audience
from sift.api.errors import InvalidRequestError, NotFoundError, Problem
from sift.storage.catalog import INACTIVE_REMEDY, LAYOUT, SHARING, THE_CATALOG, catalog_of
from sift.storage.database import read_only, reading, rows, run, writing
from sift.storage.migrations import version
from sift.storage.store_files import CATALOG
from sift.storage.unusable import unavailable_if_unusable

LISTED = "SELECT id, name, address, inactive FROM connections"
SEPARATOR = ":"
ROOTS = frozenset({"/", "\\"})
SEEING_MACHINES = frozenset({Audience.PEOPLE, Audience.AGENTS})
ELSEWHERE_REMEDY = (
    "get and related read it from there, and search finds documents there; the rest reads this machine alone"
)


@dataclass(frozen=True, slots=True)
class MachineConnection:
    id: int
    name: str
    address: str
    inactive: frozenset[str] = frozenset()


class _Row(NamedTuple):
    id: int
    name: str
    address: str
    inactive: str


def _connection(row: _Row) -> MachineConnection:
    held = cast("object", json.loads(row.inactive))
    names = cast("list[object]", held) if isinstance(held, list) else []
    return MachineConnection(row.id, row.name, row.address, frozenset(each for each in names if isinstance(each, str)))


def connections(home: Path) -> tuple[MachineConnection, ...]:
    path = home / CATALOG
    if not path.is_file():
        return ()
    with (
        unavailable_if_unusable(path, THE_CATALOG),
        closing(read_only(path)) as connection,
        reading(connection) as held,
    ):
        if version(held) <= LAYOUT.index(SHARING):
            return ()
        found = rows(held, _Row, LISTED)
    return tuple(sorted(map(_connection, found), key=lambda one: (one.name.casefold(), one.name)))


def connected(known: tuple[MachineConnection, ...], name: str) -> MachineConnection:
    if found := next((one for one in known if one.name.casefold() == name.casefold()), None):
        return found
    there = ", ".join(one.name for one in known)
    remedy = f"the machines connected are: {there}" if there else "connect a machine first"
    raise NotFoundError(f"no machine is connected as {name!r}", remedy, code=Problem.NOT_FOUND)


def keep_connection(home: Path, name: str, address: str) -> None:
    with catalog_of(home) as connection, writing(connection) as transaction:
        known = tuple(map(_connection, rows(transaction, _Row, LISTED)))
        same = [one for one in known if one.name.casefold() == name.casefold()]
        if same:
            run(transaction, "UPDATE connections SET name = ?, address = ? WHERE id = ?", (name, address, same[0].id))
        else:
            run(transaction, "INSERT INTO connections(name, address) VALUES (?, ?)", (name, address))


def forget_connection(home: Path, name: str) -> MachineConnection:
    gone = connected(connections(home), name)
    with catalog_of(home) as connection, writing(connection) as transaction:
        run(transaction, "DELETE FROM connections WHERE id = ?", (gone.id,))
    return gone


def switch_elsewhere(home: Path, names: Sequence[str], *, active: bool) -> tuple[tuple[str, bool], ...]:
    with catalog_of(home) as connection, writing(connection) as transaction:
        known = tuple(map(_connection, rows(transaction, _Row, LISTED)))
        held = {one.id: set(one.inactive) for one in known}
        switched, seen = list[tuple[str, bool]](), set[tuple[int, str]]()
        for name in names:
            machine, _, collection = name.partition(SEPARATOR)
            one = connected(known, machine)
            if (one.id, collection.casefold()) in seen:
                continue
            seen.add((one.id, collection.casefold()))
            switched.append((f"{one.name}{SEPARATOR}{collection}", collection.casefold() not in held[one.id]))
            (held[one.id].discard if active else held[one.id].add)(collection.casefold())
        for identity, inactive in held.items():
            run(
                transaction,
                "UPDATE connections SET inactive = ? WHERE id = ?",
                (json.dumps(sorted(inactive)), identity),
            )
    return tuple(switched)


def inactive_refusal(machine: str, collection: str) -> InvalidRequestError:
    said = f"the collection {machine}{SEPARATOR}{collection!r} is inactive"
    return InvalidRequestError(said, INACTIVE_REMEDY, code=Problem.INACTIVE_COLLECTION)


def placed(spec: str, known: Sequence[MachineConnection]) -> tuple[MachineConnection, str] | None:
    machine, separated, rest = spec.partition(SEPARATOR)
    if not separated or not rest or rest[0] in ROOTS:
        return None
    found = next((one for one in known if one.name.casefold() == machine.casefold()), None)
    return None if found is None else (found, rest)


def lying_elsewhere(home: Path, spec: str) -> NotFoundError | None:
    found = placed(spec, connections(home)) if SEPARATOR in spec else None
    if found is None:
        return None
    return NotFoundError(f"{spec!r} lies on the machine {found[0].name}", ELSEWHERE_REMEDY)
