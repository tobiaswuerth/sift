import contextlib
from pathlib import Path

from sift.api.ids import CollectionId
from sift.storage.database import connect, run, writing
from sift.storage.store import Whose, create_store, whose_store
from tests.unit.storage.catalogs import held_exclusively

COLLECTION = CollectionId(7)


def test_a_store_is_told_to_be_of_another_collection_only_where_it_is_read_and_found_so(tmp_path: Path) -> None:
    create_store(tmp_path / "s.sqlite", CollectionId(3))
    assert whose_store(tmp_path / "s.sqlite", COLLECTION) is Whose.OF_ANOTHER
    assert whose_store(tmp_path / "s.sqlite", CollectionId(3)) is Whose.NOT_OF_ANOTHER


def test_a_store_that_names_no_collection_or_is_no_database_or_is_absent_is_of_no_other_collection(
    tmp_path: Path,
) -> None:
    create_store(tmp_path / "s.sqlite", COLLECTION)
    with contextlib.closing(connect(tmp_path / "s.sqlite", create=False)) as connection, writing(connection) as tx:
        run(tx, "DELETE FROM meta")
    (tmp_path / "junk.sqlite").write_bytes(b"not a database\n" * 100)
    found = [whose_store(tmp_path / name, CollectionId(3)) for name in ("s.sqlite", "junk.sqlite", "gone.sqlite")]
    assert found == [Whose.NOT_OF_ANOTHER] * 3


def test_a_store_held_by_another_connection_past_the_busy_timeout_is_unreadable(tmp_path: Path) -> None:
    with held_exclusively(tmp_path / "s.sqlite", CollectionId(3)):
        assert whose_store(tmp_path / "s.sqlite", COLLECTION, 0) is Whose.UNREADABLE
