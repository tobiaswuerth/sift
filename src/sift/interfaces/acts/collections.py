from dataclasses import replace

from sift.api.browsing import Browsed, BrowseFolder
from sift.api.collections import (
    ActivateCollections,
    AddCollection,
    Audience,
    CollectionAdded,
    CollectionChanged,
    CollectionRemoved,
    CollectionsSwitched,
    DeactivateCollections,
    MoveCollections,
    RemoveCollection,
    ShowStatus,
    Status,
    StoresMoved,
)
from sift.api.documents import Documents, GetDocuments
from sift.app import browsing, collections, moving, reading_elsewhere, sharing
from sift.interfaces.acts.acting import Act, Acting


def _add(acting: Acting, request: AddCollection) -> CollectionAdded | CollectionChanged:
    return collections.add(acting.settings.home, request, acting.report)


def _status(acting: Acting, request: ShowStatus) -> Status:
    home, shown = acting.settings.home, collections.status(acting.settings.home, request, audience=acting.audience)
    if request.names or acting.audience is Audience.AGENTS:
        return shown
    return replace(shown, machines=sharing.machine_statuses(home, acting.machines, acting.audience))


def _remove(acting: Acting, request: RemoveCollection) -> CollectionRemoved:
    return collections.remove(acting.settings.home, request)


def _move(acting: Acting, request: MoveCollections) -> StoresMoved:
    return moving.move(acting.settings.home, request, acting.report)


def _activate(acting: Acting, request: ActivateCollections) -> CollectionsSwitched:
    sharing.refuse_unshared(acting.settings.home, request.names, acting.machines, active=True)
    return collections.activate(acting.settings.home, request)


def _deactivate(acting: Acting, request: DeactivateCollections) -> CollectionsSwitched:
    sharing.refuse_unshared(acting.settings.home, request.names, acting.machines, active=False)
    return collections.deactivate(acting.settings.home, request)


def _browse(acting: Acting, request: BrowseFolder) -> Browsed:
    return browsing.browse(acting.settings.home, request, audience=acting.audience)


def _get(acting: Acting, request: GetDocuments) -> Documents:
    return reading_elsewhere.documents_everywhere(acting.settings.home, request, acting.machines, acting.audience)


ADD = Act("add", AddCollection, CollectionAdded | CollectionChanged, _add, writes=True)
REMOVE = Act("rm", RemoveCollection, CollectionRemoved, _remove, writes=True)
MOVE = Act("move", MoveCollections, StoresMoved, _move, writes=True)
ACTIVATE = Act("activate", ActivateCollections, CollectionsSwitched, _activate, writes=True)
DEACTIVATE = Act("deactivate", DeactivateCollections, CollectionsSwitched, _deactivate, writes=True)
STATUS = Act("status", ShowStatus, Status, _status)
GET = Act("get", GetDocuments, Documents, _get)
BROWSE = Act("browse", BrowseFolder, Browsed, _browse)
