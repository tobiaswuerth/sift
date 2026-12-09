import contextlib
import stat
from pathlib import Path

import pytest

from sift.api.collections import ActivateCollections, AddCollection, DeactivateCollections, ShowStatus
from sift.api.errors import InvalidRequestError, NotFoundError
from sift.api.sharing import CollectionsShared, ShareCollections, UnshareCollections
from sift.app.collections import activate, add, deactivate, status
from sift.app.sharing import share, unshare
from sift.storage.catalog import LAYOUT, SHARING, known_collections
from sift.storage.database import connect, run, writing
from sift.storage.migrations import migrated
from sift.storage.store_files import CATALOG
from tests.homes import home_of

NOTES = {
    "notes/robots.md": "# Robots\n\nA robot vacuum broke.\n",
    "diary/monday.md": "# Monday\n\nThe robot vacuum broke again.\n",
}


@pytest.fixture
def home(tmp_path: Path) -> Path:
    return home_of(tmp_path, NOTES)


def shared(home: Path) -> dict[str, bool]:
    return {one.name: one.shared for one in known_collections(home)}


def test_no_collection_is_shared_until_it_is_shared_and_none_once_unshared(home: Path) -> None:
    assert shared(home) == {"diary": False, "notes": False}
    assert share(home, ShareCollections(("notes", "Notes"))) == CollectionsShared(
        shared=True, changed=("notes",), already=()
    )
    assert share(home, ShareCollections(("notes",))) == CollectionsShared(shared=True, changed=(), already=("notes",))
    assert shared(home) == {"diary": False, "notes": True}
    assert unshare(home, UnshareCollections(("notes", "diary"))) == CollectionsShared(
        shared=False, changed=("notes",), already=("diary",)
    )
    assert shared(home) == {"diary": False, "notes": False}


def test_sharing_an_unknown_collection_shares_none_of_those_named(home: Path) -> None:
    with pytest.raises(NotFoundError, match="'nope'"):
        share(home, ShareCollections(("notes", "nope")))
    assert shared(home) == {"diary": False, "notes": False}
    with pytest.raises(InvalidRequestError, match="names holds 0"):
        ShareCollections(())


def test_no_catalog_is_made_by_sharing(tmp_path: Path) -> None:
    home = tmp_path / "nowhere"
    with pytest.raises(NotFoundError):
        share(home, ShareCollections(("notes",)))
    assert not home.exists()


def test_sharing_and_activating_are_separate_switches(home: Path) -> None:
    deactivate(home, DeactivateCollections(("notes",)))
    share(home, ShareCollections(("notes",)))
    assert [(one.active, one.shared) for one in known_collections(home) if one.name == "notes"] == [(False, True)]
    activate(home, ActivateCollections(("notes",)))
    unshare(home, UnshareCollections(("notes",)))
    assert [(one.active, one.shared) for one in known_collections(home) if one.name == "notes"] == [(True, False)]


def test_a_shared_collection_added_again_stays_shared(home: Path) -> None:
    share(home, ShareCollections(("notes",)))
    (notes,) = (one for one in known_collections(home) if one.name == "notes")
    add(home, AddCollection(str(notes.folder), agents=False))
    assert shared(home) == {"diary": False, "notes": True}


def test_status_says_which_collections_are_shared(home: Path) -> None:
    share(home, ShareCollections(("diary",)))
    shown = status(home, ShowStatus())
    assert {one.name: one.shared for one in shown.collections} == {"diary": True, "notes": False}


def written_by_sift_3_0(home: Path, tmp_path: Path) -> Path:
    path = home / CATALOG
    with contextlib.closing(connect(path, create=True)) as connection, writing(connection) as transaction:
        migrated(transaction, LAYOUT[: LAYOUT.index(SHARING)], path)
        run(
            transaction,
            "INSERT INTO collections(name, folder, store, choices) VALUES (?, ?, ?, '{}')",
            ("notes", str(tmp_path / "notes"), str(home / "collections" / "notes.sqlite")),
        )
    return path


def test_a_catalog_sift_3_0_wrote_shares_nothing_and_can_share_once_upgraded(tmp_path: Path) -> None:
    home = tmp_path / "home"
    path = written_by_sift_3_0(home, tmp_path)
    path.chmod(stat.S_IREAD)
    try:
        assert shared(home) == {"notes": False}
    finally:
        path.chmod(stat.S_IREAD | stat.S_IWRITE)
    assert share(home, ShareCollections(("notes",))).changed == ("notes",)
    assert shared(home) == {"notes": True}
