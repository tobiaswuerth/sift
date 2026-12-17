import contextlib
from pathlib import Path

import pytest

from sift.api.ids import CollectionId
from sift.storage.database import connect, run, writing
from sift.storage.store import Whose, create_store, whose_store
from tests.unit.storage.catalogs import empty_database, foreign_database, held_exclusively

COLLECTION = CollectionId(7)


def test_a_store_is_of_a_collection_only_where_it_is_read_and_found_so(tmp_path: Path) -> None:
    create_store(tmp_path / "s.sqlite", CollectionId(3))
    assert whose_store(tmp_path / "s.sqlite", CollectionId(3)) is Whose.OF_COLLECTION
    assert whose_store(tmp_path / "s.sqlite", COLLECTION) is Whose.FOREIGN


def test_a_store_that_names_no_collection_is_foreign(tmp_path: Path) -> None:
    create_store(tmp_path / "s.sqlite", COLLECTION)
    with contextlib.closing(connect(tmp_path / "s.sqlite", create=False)) as connection, writing(connection) as tx:
        run(tx, "DELETE FROM meta")
    assert whose_store(tmp_path / "s.sqlite", COLLECTION) is Whose.FOREIGN


def test_a_file_that_is_no_database_or_a_database_of_something_else_is_foreign(tmp_path: Path) -> None:
    (tmp_path / "junk.sqlite").write_bytes(b"not a database\n" * 100)
    foreign_database(tmp_path / "other.sqlite")
    found = [whose_store(tmp_path / name, COLLECTION) for name in ("junk.sqlite", "other.sqlite")]
    assert found == [Whose.FOREIGN] * 2


def test_a_database_without_tables_a_file_without_bytes_and_an_absent_file_in_its_folder_are_empty(
    tmp_path: Path,
) -> None:
    empty_database(tmp_path / "bare.sqlite")
    (tmp_path / "zero.sqlite").touch()
    found = [whose_store(tmp_path / name, COLLECTION) for name in ("bare.sqlite", "zero.sqlite", "gone.sqlite")]
    assert found == [Whose.EMPTY] * 3


@pytest.mark.parametrize("folder", ["gone", "gone/deeper"])
def test_a_store_whose_folder_is_gone_is_told_so_and_not_taken_for_absent(tmp_path: Path, folder: str) -> None:
    assert whose_store(tmp_path / folder / "s.sqlite", COLLECTION) is Whose.FOLDER_GONE


def test_a_store_held_by_another_connection_past_the_busy_timeout_is_unreadable(tmp_path: Path) -> None:
    with held_exclusively(tmp_path / "s.sqlite", CollectionId(3)):
        assert whose_store(tmp_path / "s.sqlite", COLLECTION, 0) is Whose.UNREADABLE
