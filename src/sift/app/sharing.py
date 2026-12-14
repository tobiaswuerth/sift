from collections.abc import Sequence
from dataclasses import replace
from functools import partial
from pathlib import Path
from typing import Protocol

from sift.api.collections import Audience, CollectionStatus, Counted, MachineStatus, SharedCollection, ShowStatus
from sift.api.documents import Documents, GetDocuments
from sift.api.errors import NotFoundError, SiftError
from sift.api.links import FindMentions, FindSimilar, Links, ShowLinks
from sift.api.notices import notice_of
from sift.api.search import SearchResult
from sift.api.serving import machine_address
from sift.api.sharing import (
    CONNECTED_ADDRESS,
    CandidatesFound,
    CollectionsShared,
    ConnectMachine,
    DisconnectMachine,
    FindCandidates,
    MachineConnected,
    MachineDisconnected,
    NamedMachine,
    ShareCollections,
    SharedListed,
    UnshareCollections,
)
from sift.app.collections import status, turned
from sift.app.together import each_at_once
from sift.storage.catalog import set_shared
from sift.storage.collection_names import name_refusal
from sift.storage.connections import (
    SEPARATOR,
    MachineConnection,
    connected,
    connections,
    forget_connection,
    keep_connection,
)
from sift.storage.database import private_folder

UNSHARED_REMEDY = "see what that machine shares in the status of this home"


class Machines(Protocol):
    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]: ...

    def introduced(self, machine: NamedMachine) -> tuple[SharedCollection, ...]:
        return self.listed(machine, Audience.PEOPLE)

    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound: ...

    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents: ...

    def searched_from(
        self, machine: NamedMachine, request: FindSimilar | FindMentions, audience: Audience
    ) -> SearchResult: ...

    def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links: ...


def _switched(home: Path, names: Sequence[str], *, shared: bool) -> CollectionsShared:
    switched = set_shared(home, names, shared=shared)
    return CollectionsShared(shared, *turned([(one.name, one.shared) for one in switched], now=shared))


def share(home: Path, request: ShareCollections) -> CollectionsShared:
    return _switched(home, request.names, shared=True)


def unshare(home: Path, request: UnshareCollections) -> CollectionsShared:
    return _switched(home, request.names, shared=False)


def connect(home: Path, request: ConnectMachine, machines: Machines) -> MachineConnected:
    refused = name_refusal(request.name, "machine")
    if refused is not None:
        raise refused
    machine = NamedMachine(request.name, machine_address(request.address, CONNECTED_ADDRESS))
    listed = machines.introduced(machine)
    private_folder(home)
    keep_connection(home, request.name, request.address)
    return MachineConnected(request.name, machine.address.address, listed)


def disconnect(home: Path, request: DisconnectMachine) -> MachineDisconnected:
    return MachineDisconnected(forget_connection(home, request.name).name)


def _machine_status(machines: Machines, audience: Audience, one: MachineConnection) -> MachineStatus:
    machine = NamedMachine(one.name, machine_address(one.address, CONNECTED_ADDRESS))
    try:
        listed = machines.listed(machine, audience)
    except SiftError as error:
        return MachineStatus(one.name, machine.address.address, (), notice_of(error))
    return MachineStatus(one.name, machine.address.address, listed)


def machine_statuses(home: Path, machines: Machines, audience: Audience) -> tuple[MachineStatus, ...]:
    return tuple(each_at_once(partial(_machine_status, machines, audience), connections(home)))


def _shared(one: CollectionStatus, held: Counted) -> SharedCollection:
    return SharedCollection(
        one.name, held.documents, held.chunks, held.embedded, held.model, held.fields, held.links, held.unresolved
    )


def listed(home: Path, audience: Audience) -> SharedListed:
    shown = status(home, ShowStatus(), audience=audience).collections
    return SharedListed(
        tuple(_shared(one, one.contents) for one in shown if one.active and isinstance(one.contents, Counted))
    )


def _unshared(machines: Machines, asked: tuple[MachineConnection, list[str]]) -> list[str]:
    one, names = asked
    machine = NamedMachine(one.name, machine_address(one.address, CONNECTED_ADDRESS))
    held = {each.name.casefold() for each in machines.listed(machine, Audience.PEOPLE)}
    return [f"{one.name}{SEPARATOR}{name}" for name in names if name.casefold() not in held]


def shown_shared(home: Path, statuses: Sequence[MachineStatus], names: Sequence[str]) -> tuple[MachineStatus, ...]:
    known, wanted = connections(home), dict[str, set[str]]()
    for name in names:
        machine, _, collection = name.partition(SEPARATOR)
        wanted.setdefault(connected(known, machine).name, set()).add(collection.casefold())
    kept: list[MachineStatus] = []
    for one in (each for each in statuses if each.name in wanted):
        held = tuple(each for each in one.collections if each.name.casefold() in wanted[one.name])
        missing = sorted(wanted[one.name] - {each.name.casefold() for each in held})
        if missing and one.problem is None:
            raise NotFoundError(f"{one.name} shares no collection named {missing[0]!r}", UNSHARED_REMEDY)
        kept.append(replace(one, collections=held))
    return tuple(kept)


def refuse_unshared(home: Path, names: Sequence[str], machines: Machines, *, active: bool) -> None:
    known = connections(home)
    asked: dict[int, tuple[MachineConnection, list[str]]] = {}
    for name in (one for one in names if SEPARATOR in one):
        machine, _, collection = name.partition(SEPARATOR)
        one = connected(known, machine)
        if not (active and collection.casefold() in one.inactive):
            asked.setdefault(one.id, (one, []))[1].append(collection)
    missing = [name for each in each_at_once(partial(_unshared, machines), list(asked.values())) for name in each]
    if missing:
        machine, _, collection = missing[0].partition(SEPARATOR)
        raise NotFoundError(f"{machine} shares no collection named {collection!r}", UNSHARED_REMEDY)
