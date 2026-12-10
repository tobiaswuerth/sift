from sift.api.sharing import (
    CandidatesFound,
    CollectionsShared,
    ConnectMachine,
    DisconnectMachine,
    FindCandidates,
    ListShared,
    MachineConnected,
    MachineDisconnected,
    ShareCollections,
    SharedListed,
    UnshareCollections,
)
from sift.app import candidates, sharing
from sift.interfaces.acts.acting import Act, Acting
from sift.interfaces.acts.searching import watching_of


def _share(acting: Acting, request: ShareCollections) -> CollectionsShared:
    return sharing.share(acting.settings.home, request)


def _unshare(acting: Acting, request: UnshareCollections) -> CollectionsShared:
    return sharing.unshare(acting.settings.home, request)


def _connect(acting: Acting, request: ConnectMachine) -> MachineConnected:
    return sharing.connect(acting.settings.home, request, acting.machines)


def _disconnect(acting: Acting, request: DisconnectMachine) -> MachineDisconnected:
    return sharing.disconnect(acting.settings.home, request)


def _candidates(acting: Acting, request: FindCandidates) -> CandidatesFound:
    return candidates.candidates(acting.settings.home, request, acting.models(), watching_of(acting))


def _listed(acting: Acting, _request: ListShared) -> SharedListed:
    return sharing.listed(acting.settings.home, acting.audience)


SHARE = Act("share", ShareCollections, CollectionsShared, _share, writes=True)
UNSHARE = Act("unshare", UnshareCollections, CollectionsShared, _unshare, writes=True)
CONNECT = Act("connect", ConnectMachine, MachineConnected, _connect, writes=True)
DISCONNECT = Act("disconnect", DisconnectMachine, MachineDisconnected, _disconnect, writes=True)
LIST_SHARED = Act("shared", ListShared, SharedListed, _listed)
CANDIDATES = Act("candidates", FindCandidates, CandidatesFound, _candidates)
