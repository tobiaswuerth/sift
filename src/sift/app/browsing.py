from pathlib import Path

from sift.api.browsing import Browsed, BrowseFolder, ListedDocument
from sift.api.collections import Audience
from sift.api.errors import InvalidRequestError, NotFoundError, field_at_fault
from sift.domain.text.kinds import public_id
from sift.storage.catalog import Collection, known_to, named, refuse_inactive
from sift.storage.connections import SEEING_MACHINES, lying_elsewhere
from sift.storage.listing import documents_in, folders_in
from sift.storage.store import read_store

PARENT = ".."
HERE = "."
CLIMBING_REMEDY = 'name a folder inside the collection, e.g. "2024/"'


def _folder(written: str) -> str:
    parts = [part for part in written.split("/") if part not in {"", HERE}]
    if PARENT in parts:
        raise InvalidRequestError(f"{written!r} climbs out of the collection", CLIMBING_REMEDY, "folder")
    return "".join(f"{part}/" for part in parts)


def _named_here(home: Path, name: str, audience: Audience) -> Collection:
    try:
        return named(known_to(home, audience), name)
    except NotFoundError as error:
        elsewhere = lying_elsewhere(home, f"{name}/") if audience in SEEING_MACHINES else None
        raise (elsewhere or error) from None


def browse(home: Path, request: BrowseFolder, *, audience: Audience = Audience.PEOPLE) -> Browsed:
    with field_at_fault("collection"):
        one = refuse_inactive(_named_here(home, request.collection, audience))
    folder = _folder(request.folder)
    with read_store(one.store, one.id) as transaction:
        folders = folders_in(transaction, folder)
        found = documents_in(transaction, folder, request.k + 1)
    listed = tuple(ListedDocument(public_id(one.name, row.path, row.key), row.title) for row in found[: request.k])
    return Browsed(one.name, folder, tuple(folders), listed, more=len(found) > request.k)
