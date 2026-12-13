import json
from collections.abc import Sequence

from sift.storage.database import Reading, rows
from sift.storage.documents import FieldName
from sift.storage.layout import FIELD_NAMES, LAYOUT
from sift.storage.migrations import version

HELD = "SELECT name FROM field_names ORDER BY name"
HELD_AMONG = "SELECT name FROM field_names WHERE name IN (SELECT value FROM json_each(?))"


def fields_held(transaction: Reading) -> tuple[str, ...]:
    return tuple(found.name for found in rows(transaction, FieldName, HELD))


def _as_held(name: str) -> str:
    return name.split("\N{NULL}", 1)[0]


def fields_lacked(transaction: Reading, names: Sequence[str]) -> tuple[str, ...]:
    if version(transaction) <= LAYOUT.index(FIELD_NAMES):
        return ()
    asked = [_as_held(name) for name in names]
    held = {found.name for found in rows(transaction, FieldName, HELD_AMONG, (json.dumps(asked),))}
    return tuple(name for name, as_held in zip(names, asked, strict=True) if as_held not in held)
