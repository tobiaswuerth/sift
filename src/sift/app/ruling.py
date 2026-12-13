from collections.abc import Sequence
from dataclasses import dataclass

from sift.api.errors import Problem
from sift.api.notices import Notice
from sift.domain.query.filters import Condition
from sift.domain.text.resolving import ELLIPSIS
from sift.storage.database import Reading
from sift.storage.documents import counts
from sift.storage.field_names import fields_held, fields_lacked

FIELDS_NAMED = 20
MOST_NAMED_LENGTH = 100
NO_FRONT_MATTER = "they hold no front matter: search it without filtering on fields"


@dataclass(frozen=True, slots=True)
class RuledOut:
    notices: tuple[Notice, ...] = ()


BY_LINKS = RuledOut()


def _lacked(names: Sequence[str]) -> str:
    return f"the field {names[0]!r}" if len(names) == 1 else f"any of the fields {', '.join(map(repr, names))}"


def _cut(name: str) -> str:
    return name if len(name) <= MOST_NAMED_LENGTH else name[: MOST_NAMED_LENGTH - 1] + ELLIPSIS


def _held(names: Sequence[str]) -> str:
    if not names:
        return NO_FRONT_MATTER
    named = ", ".join(_cut(name) for name in names[:FIELDS_NAMED])
    if len(names) <= FIELDS_NAMED:
        return f"filter on a field they hold: {named}"
    return f"filter on a field they hold, such as {named} ({len(names)} in all)"


def ruled_out(collection: str, transaction: Reading, found: Condition | None) -> RuledOut | None:
    if found is None:
        return None
    if found.lets_none:
        return BY_LINKS
    lacked = fields_lacked(transaction, found.needed)
    if not lacked or not counts(transaction).documents:
        return None
    said = f"none of its documents holds {_lacked(lacked)}"
    return RuledOut((Notice(Problem.FIELD_NOT_HELD, said, _held(fields_held(transaction)), collection),))
