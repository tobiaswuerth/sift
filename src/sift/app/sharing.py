from collections.abc import Sequence
from pathlib import Path

from sift.api.sharing import CollectionsShared, ShareCollections, UnshareCollections
from sift.app.collections import turned
from sift.storage.catalog import set_shared


def _switched(home: Path, names: Sequence[str], *, shared: bool) -> CollectionsShared:
    switched = set_shared(home, names, shared=shared)
    return CollectionsShared(shared, *turned([(one.name, one.shared) for one in switched], now=shared))


def share(home: Path, request: ShareCollections) -> CollectionsShared:
    return _switched(home, request.names, shared=True)


def unshare(home: Path, request: UnshareCollections) -> CollectionsShared:
    return _switched(home, request.names, shared=False)
