from collections.abc import Sequence
from dataclasses import replace
from functools import partial
from pathlib import Path

from sift.api.collections import Audience
from sift.api.documents import Documents, GetDocuments, WantedDocument
from sift.api.errors import SiftError
from sift.api.notices import notice_of
from sift.api.serving import machine_address
from sift.api.sharing import CONNECTED_ADDRESS, NamedMachine
from sift.app.documents import documents
from sift.app.sharing import Machines
from sift.app.together import each_at_once
from sift.storage.connections import SEEING_MACHINES, SEPARATOR, MachineConnection, connections, placed


def _named(machine: str, read: Documents) -> Documents:
    found = tuple(replace(one, id=f"{machine}{SEPARATOR}{one.id}") for one in read.found)
    unread = tuple(replace(one, id=f"{machine}{SEPARATOR}{one.id}" if one.id else None) for one in read.not_read)
    return Documents(found, unread)


def _read_there(
    fields: tuple[str, ...],
    reach: tuple[Machines, Audience],
    asked: tuple[MachineConnection, Sequence[WantedDocument]],
) -> Documents:
    connection, wanted = asked
    machines, audience = reach
    machine = NamedMachine(connection.name, machine_address(connection.address, CONNECTED_ADDRESS))
    try:
        read = machines.documents(machine, GetDocuments(tuple(wanted), fields), audience)
    except SiftError as error:
        return Documents((), tuple(notice_of(error, id_=f"{connection.name}{SEPARATOR}{one.id}") for one in wanted))
    return _named(connection.name, read)


def documents_everywhere(home: Path, request: GetDocuments, machines: Machines, audience: Audience) -> Documents:
    known = connections(home) if audience in SEEING_MACHINES else ()
    spread = [(placed(one.id, known), one) for one in request.documents]
    local = tuple(one for where, one in spread if where is None)
    if len(local) == len(spread):
        return documents(home, request, audience=audience)
    there: dict[int, tuple[MachineConnection, list[WantedDocument]]] = {}
    for where, one in spread:
        if where is not None:
            there.setdefault(where[0].id, (where[0], []))[1].append(replace(one, id=where[1]))
    read = [documents(home, replace(request, documents=local), audience=audience)] if local else []
    read += each_at_once(partial(_read_there, request.fields, (machines, audience)), list(there.values()))
    return Documents(
        tuple(one for each in read for one in each.found), tuple(one for each in read for one in each.not_read)
    )
