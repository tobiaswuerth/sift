from sift.api.sharing import CollectionsShared, ShareCollections, UnshareCollections
from sift.app import sharing
from sift.interfaces.acts.acting import Act, Acting


def _share(acting: Acting, request: ShareCollections) -> CollectionsShared:
    return sharing.share(acting.settings.home, request)


def _unshare(acting: Acting, request: UnshareCollections) -> CollectionsShared:
    return sharing.unshare(acting.settings.home, request)


SHARE = Act("share", ShareCollections, CollectionsShared, _share, writes=True)
UNSHARE = Act("unshare", UnshareCollections, CollectionsShared, _unshare, writes=True)
