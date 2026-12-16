import contextlib
import ntpath
import os
import posixpath
import stat
from collections.abc import Callable
from pathlib import Path, PurePath, PurePosixPath, PureWindowsPath
from typing import NamedTuple

import pytest
from hypothesis import given
from hypothesis import strategies as st

from sift.api.errors import InvalidRequestError
from sift.api.ids import CollectionId
from sift.storage.catalog import LAYOUT as CATALOG_LAYOUT
from sift.storage.catalog import (
    Collection,
    NewCollection,
    add_collection,
    catalog_of,
    known_collections,
    open_catalog,
    owe_files,
    owed_to,
)
from sift.storage.database import connect, reading, rows, run, writing
from sift.storage.ledger import owe_the_store_of, owed, reclaimed
from sift.storage.leftovers import tidied
from sift.storage.migrations import Migration, Older, migrated, refuse_lacking, writable_version
from sift.storage.rehoming import rehomed
from sift.storage.store import create_store
from sift.storage.store_files import CATALOG
from tests.files import moved_folder
from tests.unit.storage.catalogs import empty_database, folder, foreign_database, held_exclusively

type Fold = Callable[[str], str]

CASELESS: Fold = ntpath.normcase
CASED: Fold = posixpath.normcase
WINDOWS, POSIX = PureWindowsPath, PurePosixPath


class Stored(NamedTuple):
    store: str


def added(tmp_path: Path, home: Path, *names: str) -> tuple[Collection, ...]:
    with contextlib.closing(open_catalog(home)) as catalog:
        return tuple(add_collection(catalog, home, NewCollection(folder(tmp_path, name))) for name in names)


def stored(home: Path, sql: str) -> list[str]:
    with contextlib.closing(connect(home / CATALOG, create=False)) as connection, reading(connection) as transaction:
        return [each.store for each in rows(transaction, Stored, sql)]


def written_by_an_older_sift(home: Path, sql: str, parameters: tuple[str, ...] = ()) -> None:
    path = home / CATALOG
    with contextlib.closing(connect(path, create=False)) as connection:
        with reading(connection) as transaction:
            assert writable_version(transaction, 1, path) == len(CATALOG_LAYOUT)
            refuse_lacking(transaction, CATALOG_LAYOUT[:1], path)
        with writing(connection) as transaction:
            run(transaction, sql, parameters)


class Version(NamedTuple):
    number: int


INSERT = "INSERT INTO collections(name, folder, store, choices) VALUES (?, ?, ?, '{}')"


def test_a_catalog_of_the_first_layout_that_cannot_be_written_is_read_as_it_is_until_it_can(tmp_path: Path) -> None:
    home, store = tmp_path / "home", tmp_path.resolve() / "home" / "collections" / "notes.sqlite"
    with contextlib.closing(connect(home / CATALOG, create=True)) as connection, writing(connection) as transaction:
        migrated(transaction, CATALOG_LAYOUT[:1], home / CATALOG)
        run(transaction, INSERT, ("notes", str(folder(tmp_path, "notes")), str(store)))
    there = moved_folder(home, tmp_path / "there")
    path = there / CATALOG
    before = path.read_bytes()
    path.chmod(stat.S_IREAD)
    try:
        assert [one.store for one in known_collections(there)] == [store]
        assert path.read_bytes() == before
    finally:
        path.chmod(stat.S_IREAD | stat.S_IWRITE)
    assert [one.store for one in known_collections(there)] == [store]
    with contextlib.closing(connect(path, create=False)) as connection, reading(connection) as transaction:
        assert rows(transaction, Version, "PRAGMA user_version") == [Version(len(CATALOG_LAYOUT))]


def test_a_store_an_older_sift_wrote_under_the_home_in_another_case_follows_it_where_paths_ignore_case(
    tmp_path: Path,
) -> None:
    home = tmp_path / "home"
    added(tmp_path, home, "notes")
    other = home.resolve().with_name("HOME") / "collections" / "later.sqlite"
    written_by_an_older_sift(home, INSERT, ("later", str(folder(tmp_path, "later")), str(other)))
    there = moved_folder(home, tmp_path / "there")
    caseless = os.path.normcase("HOME") == os.path.normcase("home")
    expected = there.resolve() / "collections" / "later.sqlite" if caseless else other
    assert {one.name: one.store for one in known_collections(there)}["later"] == expected
    with contextlib.closing(open_catalog(there)):
        pass
    assert str(expected) in stored(there, "SELECT store FROM collections")


def test_the_store_of_a_collection_under_the_home_is_not_given_away(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (first,) = added(tmp_path, home, "a")
    first.store.unlink()
    with (
        contextlib.closing(open_catalog(home)) as catalog,
        pytest.raises(InvalidRequestError, match="is the store of the collection 'a'"),
    ):
        add_collection(catalog, home, NewCollection(folder(tmp_path, "b"), store=first.store))


def test_a_store_owed_that_its_collection_under_the_home_holds_is_forgiven_and_kept(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    owe_files(home, notes.store, notes.id)
    assert tidied(home, notes.id) == ()
    assert notes.store.is_file()
    assert owed_to(home, notes.id) == ()


def test_a_store_owed_that_cannot_be_read_now_is_kept_and_stays_owed_to_be_tried_on_a_later_run(
    tmp_path: Path,
) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    owing = tmp_path / "held" / "other.sqlite"
    owing.parent.mkdir()
    owe_files(home, owing, notes.id)
    unlinked: list[Path] = []
    with held_exclusively(owing, CollectionId(9)), catalog_of(home) as catalog, writing(catalog) as transaction:
        (debt,) = owed(transaction)
        assert reclaimed(transaction, debt, unlinked.append, 0) == (owing,)
    assert (unlinked, owing.is_file()) == ([], True)
    assert owed_to(home, notes.id) == (owing,)


REMOVED = CollectionId(9)


def own_store(path: Path) -> None:
    create_store(path, REMOVED)


def another_collections_store(path: Path) -> None:
    create_store(path, CollectionId(5))


def junk_file(path: Path) -> None:
    path.write_bytes(b"not a database\n" * 100)


def zero_bytes(path: Path) -> None:
    path.touch()


@pytest.mark.parametrize("make", [another_collections_store, foreign_database, junk_file])
def test_a_store_owed_that_is_no_store_of_its_collection_is_kept_and_no_longer_owed(
    tmp_path: Path, make: Callable[[Path], None]
) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    owing = tmp_path / "other" / "x.sqlite"
    owing.parent.mkdir()
    make(owing)
    before = owing.read_bytes()
    owe_files(home, owing, REMOVED)
    assert tidied(home, notes.id) == ()
    assert (owing.read_bytes(), owed_to(home, REMOVED)) == (before, ())


@pytest.mark.parametrize("make", [own_store, empty_database, zero_bytes])
def test_a_store_owed_that_is_its_collection_s_or_holds_nothing_is_deleted_and_no_longer_owed(
    tmp_path: Path, make: Callable[[Path], None]
) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    owing = tmp_path / "other" / "x.sqlite"
    owing.parent.mkdir()
    make(owing)
    owe_files(home, owing, REMOVED)
    assert tidied(home, notes.id) == ()
    assert (owing.exists(), owed_to(home, REMOVED)) == (False, ())


def test_a_store_owed_that_is_gone_from_its_folder_is_no_longer_owed(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    owing = tmp_path / "other" / "x.sqlite"
    owing.parent.mkdir()
    owe_files(home, owing, REMOVED)
    assert (tidied(home, notes.id), owed_to(home, REMOVED)) == ((), ())


def test_a_store_owed_whose_folder_is_gone_stays_owed_and_is_deleted_once_the_folder_is_back(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    owing = tmp_path / "drive" / "x.sqlite"
    owe_files(home, owing, REMOVED)
    assert (tidied(home, notes.id), owed_to(home, REMOVED)) == ((), (owing,))
    owing.parent.mkdir()
    own_store(owing)
    assert (tidied(home, notes.id), owing.exists(), owed_to(home, REMOVED)) == ((), False, ())


def test_an_add_over_a_foreign_database_where_a_removed_collection_had_its_store_is_refused_and_leaves_it(
    tmp_path: Path,
) -> None:
    home = tmp_path / "home"
    (first,) = added(tmp_path, home, "a")
    with contextlib.closing(open_catalog(home)) as catalog, writing(catalog) as transaction:
        owe_the_store_of(transaction, first.id)
        run(transaction, "DELETE FROM collections")
    first.store.unlink()
    foreign_database(first.store)
    before = first.store.read_bytes()
    with contextlib.closing(open_catalog(home)) as catalog, pytest.raises(InvalidRequestError, match="exists already"):
        add_collection(catalog, home, NewCollection(folder(tmp_path, "b"), store=first.store))
    assert tidied(home) == ()
    assert (first.store.read_bytes(), owed_to(home, first.id)) == (before, ())


def test_an_add_where_a_removed_collection_had_its_store_on_a_drive_not_there_is_not_told_the_store_is_open(
    tmp_path: Path,
) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    store = tmp_path / "drive" / "x.sqlite"
    owe_files(home, store, REMOVED)
    with contextlib.closing(open_catalog(home)) as catalog:
        made = add_collection(catalog, home, NewCollection(folder(tmp_path, "b"), store=store))
    assert (made.store, store.is_file(), notes.id in {one.id for one in known_collections(home)}) == (store, True, True)


def test_owed_leftovers_follow_the_home_and_those_placed_elsewhere_stay(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    elsewhere = tmp_path.resolve() / "big" / "gone.sqlite"
    owe_files(home, home.resolve() / "collections" / "gone.sqlite", notes.id)
    owe_files(home, elsewhere, notes.id)
    there = moved_folder(home, tmp_path / "there")
    assert owed_to(there, notes.id) == (elsewhere, there.resolve() / "collections" / "gone.sqlite")


def test_a_moved_home_whose_catalog_cannot_be_written_is_read_right_and_left_as_it_was(tmp_path: Path) -> None:
    added(tmp_path, tmp_path / "home", "notes")
    there = moved_folder(tmp_path / "home", tmp_path / "there")
    path = there / CATALOG
    before = path.read_bytes()
    path.chmod(stat.S_IREAD)
    try:
        assert [one.store for one in known_collections(there)] == [there.resolve() / "collections" / "notes.sqlite"]
        assert path.read_bytes() == before
    finally:
        path.chmod(stat.S_IREAD | stat.S_IWRITE)


def test_a_catalog_of_this_layout_is_read_and_written_by_a_sift_knowing_only_the_first_layout(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    with contextlib.closing(connect(home / CATALOG, create=False)) as connection, writing(connection) as transaction:
        owe_the_store_of(transaction, CollectionId(notes.id))
    there = moved_folder(home, tmp_path / "there")
    later = there.resolve() / "collections" / "later.sqlite"
    written_by_an_older_sift(there, INSERT, ("later", str(folder(tmp_path, "later")), str(later)))
    written_by_an_older_sift(there, "UPDATE collections SET active = 0 WHERE name = 'notes'")
    assert {one.name: (one.store, one.active) for one in known_collections(there)} == {
        "later": (later, True),
        "notes": (there.resolve() / "collections" / "notes.sqlite", False),
    }
    assert owed_to(there, notes.id) == (there.resolve() / "collections" / "notes.sqlite",)


def test_a_store_that_would_take_the_place_of_another_stays_where_it_was_and_the_catalog_opens(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (_, notes) = added(tmp_path, home, "diary", "notes")
    there = moved_folder(home, tmp_path / "there")
    taken = there.resolve() / "collections" / "notes.sqlite"
    insert = "INSERT INTO collections(name, folder, store, choices) VALUES ('later', ?, ?, '{}')"
    written_by_an_older_sift(there, insert, (str(folder(tmp_path, "later")), str(taken)))
    gone = ("collections", "gone.sqlite")
    owed = "INSERT INTO leftovers(store, collection) VALUES (?, 9)"
    written_by_an_older_sift(there, owed, (str(home.resolve().joinpath(*gone)),))
    written_by_an_older_sift(there, owed, (str(there.resolve().joinpath(*gone)),))
    with contextlib.closing(open_catalog(there)):
        pass
    assert sorted(stored(there, "SELECT store FROM collections")) == sorted(
        [str(there.resolve() / "collections" / "diary.sqlite"), str(notes.store), str(taken)]
    )
    assert sorted(stored(there, "SELECT store FROM leftovers")) == sorted(
        [str(home.resolve().joinpath(*gone)), str(there.resolve().joinpath(*gone))]
    )


def test_a_catalog_a_newer_sift_can_live_with_is_rehomed_with_its_home(tmp_path: Path) -> None:
    home = tmp_path / "home"
    (notes,) = added(tmp_path, home, "notes")
    later = (*CATALOG_LAYOUT, Migration(("CREATE INDEX added ON collections(folder)",), Older.WRITES))
    with contextlib.closing(connect(home / CATALOG, create=False)) as connection, writing(connection) as transaction:
        migrated(transaction, later, home / CATALOG)
    there = moved_folder(home, tmp_path / "there")
    assert owed_to(there, notes.id) == ()
    assert stored(there, "SELECT store FROM collections") == [str(there.resolve() / "collections" / "notes.sqlite")]


@pytest.mark.parametrize(
    "path, recorded, home, fold, expected",
    [
        (WINDOWS("D:/Home/s/a.sqlite"), WINDOWS("d:/home"), WINDOWS("E:/h"), CASELESS, WINDOWS("E:/h/s/a.sqlite")),
        (WINDOWS("D:/Home/s/a.sqlite"), WINDOWS("D:/home"), WINDOWS("E:/h"), CASED, WINDOWS("D:/Home/s/a.sqlite")),
        (WINDOWS("D:/home2/a.sqlite"), WINDOWS("D:/home"), WINDOWS("E:/h"), CASELESS, WINDOWS("D:/home2/a.sqlite")),
        (WINDOWS("D:/home/a.sqlite"), WINDOWS("D:/home"), WINDOWS("d:/HOME"), CASELESS, WINDOWS("D:/home/a.sqlite")),
        (WINDOWS("D:/home/a.sqlite"), WINDOWS("D:/home"), WINDOWS("d:/HOME"), CASED, WINDOWS("d:/HOME/a.sqlite")),
        (POSIX("/srv/home/s/a.sqlite"), POSIX("/srv/home"), POSIX("/mnt/h"), CASED, POSIX("/mnt/h/s/a.sqlite")),
        (POSIX("/srv/Home/a.sqlite"), POSIX("/srv/home"), POSIX("/mnt/h"), CASED, POSIX("/srv/Home/a.sqlite")),
        (POSIX("/srv/Home/a.sqlite"), POSIX("/srv/home"), POSIX("/mnt/h"), CASELESS, POSIX("/mnt/h/a.sqlite")),
        (POSIX("/srv/homes/a.sqlite"), POSIX("/srv/home"), POSIX("/mnt/h"), CASED, POSIX("/srv/homes/a.sqlite")),
        (POSIX("/srv"), POSIX("/srv/home"), POSIX("/mnt/h"), CASED, POSIX("/srv")),
    ],
)
def test_a_store_under_the_recorded_home_by_whole_components_goes_where_the_home_went(
    path: PurePath, recorded: PurePath, home: PurePath, fold: Fold, expected: PurePath
) -> None:
    assert rehomed(path, recorded, home, fold) == expected


names = st.text(st.sampled_from("aAbB\N{LATIN SMALL LETTER E WITH ACUTE}"), min_size=1, max_size=3)
parts = st.lists(names, min_size=1, max_size=3)
flavours = st.sampled_from([(POSIX, "/", CASED), (WINDOWS, "C:/", CASELESS)])


@given(flavours, parts, parts)
def test_the_stores_of_a_home_that_stayed_where_it_was_stay_too(
    flavour: tuple[type[PurePath], str, Fold], home: list[str], path: list[str]
) -> None:
    kind, root, fold = flavour
    at = kind(root, *home)
    assert rehomed(kind(root, *path), at, at, fold) == kind(root, *path)
    assert rehomed(at.joinpath(*path), at, at, fold) == at.joinpath(*path)


@given(flavours, parts, parts, parts)
def test_a_store_under_a_home_moved_there_and_back_is_where_it_was(
    flavour: tuple[type[PurePath], str, Fold], one: list[str], other: list[str], path: list[str]
) -> None:
    kind, root, fold = flavour
    first, second = kind(root, *one), kind(root, *other)
    store = first.joinpath(*path)
    assert rehomed(rehomed(store, first, second, fold), second, first, fold) == store
