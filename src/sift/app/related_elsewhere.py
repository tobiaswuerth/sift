from collections.abc import Callable
from dataclasses import replace
from functools import partial
from pathlib import Path
from typing import NamedTuple

from sift.api.collections import Audience
from sift.api.errors import SiftError
from sift.api.links import FindMentions, FindSimilar, LinkIn, LinkOut, Links, ShowLinks
from sift.api.search import Hit, SearchResult
from sift.api.serving import machine_address
from sift.api.sharing import CONNECTED_ADDRESS, NamedMachine
from sift.app.sharing import Machines
from sift.storage.connections import SEEING_MACHINES, SEPARATOR, connections, inactive_refusal, placed

type FromNote = FindSimilar | FindMentions


class _There(NamedTuple):
    machine: NamedMachine
    spec: str
    inactive: frozenset[str]


def _there(home: Path, spec: str, audience: Audience) -> _There | None:
    found = placed(spec, connections(home)) if audience in SEEING_MACHINES else None
    if found is None:
        return None
    one, rest = found
    collection = rest.partition("/")[0]
    if collection.casefold() in one.inactive:
        raise inactive_refusal(one.name, collection)
    return _There(NamedMachine(one.name, machine_address(one.address, CONNECTED_ADDRESS)), rest, one.inactive)


def _own(machine: str, names: tuple[str, ...]) -> tuple[str, ...]:
    prefix = f"{machine}{SEPARATOR}".casefold()
    return tuple(name[len(prefix) :] if name.casefold().startswith(prefix) else name for name in names)


def _named(machine: str, spec: str | None) -> str | None:
    return None if spec is None else f"{machine}{SEPARATOR}{spec}"


def _hit(machine: str, hit: Hit) -> Hit:
    also = tuple(f"{machine}{SEPARATOR}{each}" for each in hit.also)
    return replace(
        hit, id=f"{machine}{SEPARATOR}{hit.id}", collection=f"{machine}{SEPARATOR}{hit.collection}", also=also
    )


def _out(machine: str, link: LinkOut) -> LinkOut:
    ambiguous = tuple(f"{machine}{SEPARATOR}{each}" for each in link.ambiguous)
    return replace(link, id=_named(machine, link.id), ambiguous=ambiguous, through=_named(machine, link.through))


def _in(machine: str, link: LinkIn) -> LinkIn:
    return replace(link, id=f"{machine}{SEPARATOR}{link.id}", through=_named(machine, link.through))


def _asked[A](there: _There, ask: Callable[[], A]) -> A:
    try:
        return ask()
    except SiftError as error:
        here = f"{there.machine.name}{SEPARATOR}{there.spec}"
        message = error.message.replace(repr(there.spec), repr(here))
        raise type(error)(message, error.remedy, error.field, code=error.code) from None


def searched_there(home: Path, request: FromNote, machines: Machines, audience: Audience) -> SearchResult | None:
    there = _there(home, request.id, audience)
    if there is None:
        return None
    machine = there.machine
    asked = replace(
        request,
        id=there.spec,
        collections=_own(machine.name, request.collections),
        links_to=_own(machine.name, request.links_to),
        linked_from=_own(machine.name, request.linked_from),
    )
    found = _asked(there, partial(machines.searched_from, machine, asked, audience))
    kept = (each for each in found.hits if each.collection.casefold() not in there.inactive)
    return replace(found, hits=tuple(_hit(machine.name, each) for each in kept))


def links_there(home: Path, request: ShowLinks, machines: Machines, audience: Audience) -> Links | None:
    there = _there(home, request.id, audience)
    if there is None:
        return None
    machine = there.machine
    found = _asked(there, partial(machines.links, machine, replace(request, id=there.spec), audience))
    out = None if found.out is None else tuple(_out(machine.name, each) for each in found.out)
    into = None if found.into is None else tuple(_in(machine.name, each) for each in found.into)
    return replace(found, id=f"{machine.name}{SEPARATOR}{found.id}", out=out, into=into)
