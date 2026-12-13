import contextlib
import json
import sqlite3
import stat
from collections.abc import Generator, Sequence
from pathlib import Path

import pytest

from sift.api.errors import StoreUnavailableError
from sift.api.fields import Fields
from sift.api.ids import CollectionId
from sift.storage.database import reading, run, run_each, writing
from sift.storage.field_names import fields_held, fields_lacked
from sift.storage.layout import LAYOUT
from sift.storage.migrations import Migration, Older, version
from sift.storage.store import create_store, open_store, read_store

COLLECTION = CollectionId(3)
SOURCE = "INSERT INTO sources(id, path, modified_ns, size, folded) VALUES (1, 'a.jsonl', 0, 0, '')"
DOCUMENT = "INSERT INTO documents(source, key, digest, title, fields) VALUES (1, ?, 'd', 't', ?)"
PREVIOUS = LAYOUT[:1]


def written(connection: sqlite3.Connection, held: Sequence[Fields | str], start: int = 0) -> None:
    with writing(connection) as transaction:
        if not start:
            run(transaction, SOURCE)
        texts = [each if isinstance(each, str) else json.dumps(each) for each in held]
        run_each(transaction, DOCUMENT, [(str(start + at), text) for at, text in enumerate(texts)])


@contextlib.contextmanager
def stored(
    folder: Path, held: Sequence[Fields | str], layout: Sequence[Migration] = LAYOUT
) -> Generator[sqlite3.Connection]:
    path = folder / "s.sqlite"
    create_store(path, COLLECTION, layout)
    with contextlib.closing(open_store(path, COLLECTION, layout)) as connection:
        written(connection, held)
        yield connection


def held_in(connection: sqlite3.Connection) -> tuple[str, ...]:
    with reading(connection) as transaction:
        return fields_held(transaction)


def test_a_store_holds_the_name_of_every_field_its_documents_hold_however_rare(tmp_path: Path) -> None:
    documents: list[Fields] = [{"title": "a", "published": "2024-01-02"}, *[{"title": "b"}] * 50, {"rare": 1}]
    with stored(tmp_path, documents) as connection:
        assert held_in(connection) == ("published", "rare", "title")


def test_the_fields_a_filter_needs_and_no_document_holds_are_those_lacked(tmp_path: Path) -> None:
    with stored(tmp_path, [{"published": "2024", "Year": 2024}]) as connection, reading(connection) as transaction:
        assert fields_lacked(transaction, ("year", "published", "Year", "")) == ("year", "")
        assert fields_lacked(transaction, ()) == ()


def test_a_store_without_documents_or_front_matter_holds_no_field(tmp_path: Path) -> None:
    with stored(tmp_path, []) as connection:
        assert held_in(connection) == ()
    with stored(tmp_path / "plain", [{}, {}]) as connection:
        assert held_in(connection) == ()


def test_fields_written_as_anything_but_an_object_name_no_field_and_fail_no_write(tmp_path: Path) -> None:
    with stored(tmp_path, ["[1, 2]", '"text"', "7", '{"kept": [1]}']) as connection:
        assert held_in(connection) == ("kept",)


def test_a_field_stays_held_once_its_last_document_is_gone(tmp_path: Path) -> None:
    with stored(tmp_path, [{"gone": 1}, {"kept": 1}]) as connection:
        with writing(connection) as transaction:
            run(transaction, "DELETE FROM documents WHERE key = '0'")
        assert held_in(connection) == ("gone", "kept")


def test_fields_changed_in_place_are_held_too(tmp_path: Path) -> None:
    with stored(tmp_path, [{"old": 1}]) as connection:
        with writing(connection) as transaction:
            run(transaction, "UPDATE documents SET fields = ?", (json.dumps({"new\N{NULL}x": 1}),))
        assert held_in(connection) == ("new", "old")


def test_a_store_of_the_previous_layout_is_brought_up_to_hold_the_fields_of_its_documents(tmp_path: Path) -> None:
    held: list[Fields | str] = [{"published": "2024"}, "[1, 2]", "7", {"created": "2023", "t\N{NULL}x": ["a"]}]
    with stored(tmp_path, held, PREVIOUS):
        pass
    with contextlib.closing(open_store(tmp_path / "s.sqlite", COLLECTION)) as connection:
        assert held_in(connection) == ("created", "published", "t")
        with reading(connection) as transaction:
            assert version(transaction) == len(LAYOUT)


def test_the_previous_sift_still_writes_a_store_of_this_layout_and_its_fields_are_held(tmp_path: Path) -> None:
    with stored(tmp_path, [{"published": "2024"}]):
        pass
    with contextlib.closing(open_store(tmp_path / "s.sqlite", COLLECTION, PREVIOUS)) as connection:
        written(connection, [{"added": "by the previous sift"}], start=1)
    with contextlib.closing(open_store(tmp_path / "s.sqlite", COLLECTION)) as connection:
        assert held_in(connection) == ("added", "published")


def test_a_store_of_the_previous_layout_that_may_only_be_read_is_read_as_it_is_with_no_field_known_lacked(
    tmp_path: Path,
) -> None:
    with stored(tmp_path, [{"published": "2024"}], PREVIOUS):
        pass
    path = tmp_path / "s.sqlite"
    before = path.stat().st_mtime_ns
    path.chmod(stat.S_IREAD)
    try:
        with read_store(path, COLLECTION) as transaction:
            assert fields_lacked(transaction, ("year", "published")) == ()
            assert version(transaction) == len(PREVIOUS)
    finally:
        path.chmod(stat.S_IREAD | stat.S_IWRITE)
    assert path.stat().st_mtime_ns == before


def test_a_store_of_the_previous_layout_read_for_a_search_is_brought_up_to_date_first(tmp_path: Path) -> None:
    with stored(tmp_path, [{"published": "2024"}], PREVIOUS):
        pass
    with read_store(tmp_path / "s.sqlite", COLLECTION) as transaction:
        assert fields_lacked(transaction, ("year", "published")) == ("year",)


@pytest.mark.parametrize("older, read", [(Older.WRITES, True), (Older.READS, False), (Older.LOCKED_OUT, False)])
def test_a_store_that_may_only_be_read_is_read_as_it_is_only_where_its_later_layout_merely_adds(
    tmp_path: Path, older: Older, *, read: bool
) -> None:
    with stored(tmp_path, [{"kept": 1}]):
        pass
    path = tmp_path / "s.sqlite"
    later = (*LAYOUT, Migration(("CREATE TABLE added(x INTEGER) STRICT",), older))
    path.chmod(stat.S_IREAD)
    try:
        if read:
            with read_store(path, COLLECTION, later) as transaction:
                assert version(transaction) == len(LAYOUT)
        else:
            with pytest.raises(StoreUnavailableError, match="marked read-only"), read_store(path, COLLECTION, later):
                pass
    finally:
        path.chmod(stat.S_IREAD | stat.S_IWRITE)


def test_a_name_is_held_and_asked_up_to_its_first_nul_as_sqlite_reads_a_field_by_it(tmp_path: Path) -> None:
    with stored(tmp_path, [{"a\N{NULL}b": 1}, {"c": 1}]) as connection, reading(connection) as transaction:
        assert fields_held(transaction) == ("a", "c")
        assert fields_lacked(transaction, ("a", "a\N{NULL}c", "c\N{NULL}d", "ab", "\N{NULL}")) == ("ab", "\N{NULL}")
