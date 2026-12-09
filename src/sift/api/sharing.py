from dataclasses import dataclass
from typing import Annotated

from sift.api.collections import MOST_NAMED
from sift.api.described import NAME_LENGTH, Bounds, Help
from sift.api.requests import Request


@dataclass(frozen=True, slots=True)
class ShareCollections(Request):
    names: Annotated[
        tuple[str, ...],
        Help("the collections other machines may search, once this home answers them"),
        Bounds(1, MOST_NAMED),
        NAME_LENGTH,
    ]


@dataclass(frozen=True, slots=True)
class UnshareCollections(Request):
    names: Annotated[
        tuple[str, ...], Help("the collections other machines may search no more"), Bounds(1, MOST_NAMED), NAME_LENGTH
    ]


@dataclass(frozen=True, slots=True)
class CollectionsShared:
    shared: bool
    changed: tuple[str, ...]
    already: tuple[str, ...]
