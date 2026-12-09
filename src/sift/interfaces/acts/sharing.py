from sift.api.sharing import (
    CollectionsShared,
    ConnectMachine,
    DisconnectMachine,
    ListShared,
    MachineConnected,
    MachineDisconnected,
    ShareCollections,
    SharedListed,
    UnshareCollections,
)
from sift.app import sharing
from sift.interfaces.acts.acting import Act, Acting


def _share(acting: Acting, request: ShareCollections) -> CollectionsShared:
    return sharing.share(acting.settings.home, request)


def _unshare(acting: Acting, request: UnshareCollections) -> CollectionsShared:
    return sharing.unshare(acting.settings.home, request)


def _connect(acting: Acting, request: ConnectMachine) -> MachineConnected:
    return sharing.connect(acting.settings.home, request, acting.machines)


def _disconnect(acting: Acting, request: DisconnectMachine) -> MachineDisconnected:
    return sharing.disconnect(acting.settings.home, request)


def _listed(acting: Acting, _request: ListShared) -> SharedListed:
    return sharing.listed(acting.settings.home, acting.audience)


SHARE = Act("share", ShareCollections, CollectionsShared, _share, writes=True)
UNSHARE = Act("unshare", UnshareCollections, CollectionsShared, _unshare, writes=True)
CONNECT = Act("connect", ConnectMachine, MachineConnected, _connect, writes=True)
DISCONNECT = Act("disconnect", DisconnectMachine, MachineDisconnected, _disconnect, writes=True)
LIST_SHARED = Act("shared", ListShared, SharedListed, _listed)
