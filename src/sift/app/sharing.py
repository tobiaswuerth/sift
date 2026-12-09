from collections.abc import Sequence
from pathlib import Path
from typing import Protocol

from sift.api.collections import Audience, CollectionStatus, Counted, MachineStatus, SharedCollection, ShowStatus
from sift.api.errors import SiftError
from sift.api.notices import notice_of
from sift.api.serving import machine_address
from sift.api.sharing import (
    CONNECTED_ADDRESS,
    CollectionsShared,
    ConnectMachine,
    DisconnectMachine,
    MachineConnected,
    MachineDisconnected,
    NamedMachine,
    ShareCollections,
    SharedListed,
    UnshareCollections,
)
from sift.app.collections import status, turned
from sift.storage.catalog import set_shared
from sift.storage.collection_names import name_refusal
from sift.storage.connections import MachineConnection, connections, forget_connection, keep_connection
from sift.storage.database import private_folder


class Machines(Protocol):
    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]: ...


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
    listed = machines.listed(machine, Audience.PEOPLE)
    private_folder(home)
    keep_connection(home, request.name, request.address)
    return MachineConnected(request.name, machine.address.address, listed)


def disconnect(home: Path, request: DisconnectMachine) -> MachineDisconnected:
    return MachineDisconnected(forget_connection(home, request.name).name)


def _machine_status(one: MachineConnection, machines: Machines, audience: Audience) -> MachineStatus:
    machine = NamedMachine(one.name, machine_address(one.address, CONNECTED_ADDRESS))
    try:
        listed = machines.listed(machine, audience)
    except SiftError as error:
        return MachineStatus(one.name, machine.address.address, (), notice_of(error))
    return MachineStatus(one.name, machine.address.address, listed)


def machine_statuses(home: Path, machines: Machines, audience: Audience) -> tuple[MachineStatus, ...]:
    return tuple(_machine_status(one, machines, audience) for one in connections(home))


def _shared(one: CollectionStatus, held: Counted) -> SharedCollection:
    return SharedCollection(one.name, held.documents, held.chunks, held.embedded, held.model)


def listed(home: Path, audience: Audience) -> SharedListed:
    shown = status(home, ShowStatus(), audience=audience).collections
    return SharedListed(
        tuple(_shared(one, one.contents) for one in shown if one.active and isinstance(one.contents, Counted))
    )
