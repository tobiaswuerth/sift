import json
import re
import sqlite3
import tempfile
import tracemalloc
from collections.abc import Generator
from contextlib import contextmanager
from pathlib import Path
from typing import NamedTuple, cast

import numpy as np

from sift.domain.arrays import Ascending, Ids, first, ints
from sift.domain.codec.codes import Bits, Halves, codes, rows_of
from sift.storage.database import Connection, reading, run, writing
from sift.storage.vectors import (
    LOOKUP_ROWS,
    AddedReach,
    CodesState,
    added_reach,
    codes_of,
    codes_state,
    pending,
    put_vectors,
    resident_codes_added,
)
from tests.keyword_stores import SMALL, Round, applied, opened_store


@contextmanager
def store_of_many(count: int = 2000) -> Generator[tuple[Connection, Ids]]:
    many: Round = {f"{n:05}.md": ("", "T", f"w{n}") for n in range(count)}
    with tempfile.TemporaryDirectory() as folder, opened_store(Path(folder), 3, SMALL) as connection:
        applied(connection, [many])
        with reading(connection) as transaction:
            ids = np.array([row.chunk for row in pending(transaction, 0, count)], np.int64)
        yield connection, ids


def embedded(connection: Connection, chunks: Ids) -> None:
    with writing(connection) as transaction:
        put_vectors(transaction, chunks, matrix_of(chunks), "m")


def matrix_of(chunks: Ids) -> Halves:
    found = np.stack([np.random.default_rng(chunk).normal(size=16) for chunk in ints(chunks)])
    return found.astype(np.float16)


type Known = tuple[Ascending, ...]


def held(connection: Connection) -> tuple[CodesState, Known]:
    with reading(connection) as transaction:
        return codes_state(transaction), (Ascending(codes_of(transaction)[0]),)


def counted_ticks(connection: Connection) -> list[int]:
    ticks: list[int] = []

    def tick() -> int:
        ticks.append(1)
        return 0

    connection.set_progress_handler(tick, 100)
    return ticks


def returned_rows(connection: Connection) -> list[tuple[object, ...]]:
    returned: list[tuple[object, ...]] = []

    def row_of(_cursor: sqlite3.Cursor, row: tuple[object, ...]) -> tuple[object, ...]:
        returned.append(row)
        return row

    connection.row_factory = row_of
    return returned


ADDED_READ = re.compile(r"json_each\('(\[[^']*\])'\).*chunk >= (-?\d+)", re.DOTALL)


class Read(NamedTuple):
    listed: tuple[int, ...]
    start: int


def read_of(statements: list[str]) -> Read:
    (found,) = [read for each in statements if (read := ADDED_READ.search(each))]
    return Read(tuple(cast("list[int]", json.loads(found[1]))), int(found[2]))


def held_after(known: Known, start: int) -> int:
    return sum(int((part.values >= start).sum()) for part in known)


class Added(NamedTuple):
    ids: Ids
    bits: Bits
    ticks: int
    read: Read
    returned: int


def added_since(connection: Connection, since: CodesState, known: Known) -> Added:
    statements: list[str] = []
    with reading(connection) as transaction:
        now = codes_state(transaction)
        assert now.only_added_since(since)
        ticks = counted_ticks(connection)
        connection.set_trace_callback(statements.append)
        returned = returned_rows(connection)
        found = resident_codes_added(transaction, since, known, now.vectors - since.vectors)
        connection.row_factory = None
        connection.set_trace_callback(None)
        connection.set_progress_handler(None, 0)
        assert found is not None
        assert resident_codes_added(transaction, since, known, now.vectors - since.vectors - 1) is None
        assert resident_codes_added(transaction, since, known, now.vectors - since.vectors + 1) is None
    added, bits = found
    read, codes_returned = read_of(statements), sum(isinstance(row[-1], bytes) for row in returned)
    assert codes_returned == len(added) + held_after(known, read.start)
    return Added(added, rows_of(bits, np.arange(len(added))), len(ticks), read, codes_returned)


def test_codes_of_passages_waiting_below_those_held_and_after_them_are_read_without_those_held() -> None:
    with store_of_many() as (connection, ids):
        embedded(connection, ids[:1990])
        embedded(connection, ids[1995:1999])
        since, known = held(connection)
        assert (since.waiting, since.added_from) == (tuple(ints(ids[1990:1995])), ids[1998] + 1)
        embedded(connection, ids[1990:1995])
        embedded(connection, ids[1999:])
        added, bits, ticks, _, _ = added_since(connection, since, known)
        assert sorted(ints(added)) == [*ints(ids[1990:1995]), ids[1999]]
        assert np.array_equal(bits[np.argsort(added)], codes(matrix_of(np.sort(added)).astype(np.float32)))
        assert ticks < 20


def test_a_passage_waiting_below_every_code_held_is_read_alone() -> None:
    with store_of_many() as (connection, ids):
        embedded(connection, ids[1:])
        since, known = held(connection)
        assert (since.waiting, since.added_from) == ((first(ids),), ids[-1] + 1)
        embedded(connection, ids[:1])
        added, _, ticks, _, _ = added_since(connection, since, known)
        assert ints(added) == [first(ids)]
        assert ticks < 20


def test_beyond_the_passages_listed_waiting_the_codes_are_read_from_the_next_one_on() -> None:
    with store_of_many() as (connection, ids):
        waiting = np.concatenate((ids[[3, 7, 11]], ids[1990:1995]))
        embedded(connection, np.setdiff1d(ids, waiting))
        with reading(connection) as transaction:
            since = codes_state(transaction, most=2)
            known = (Ascending(codes_of(transaction)[0]),)
        assert (since.waiting, since.added_from) == (tuple(ints(ids[[3, 7]])), ids[11])
        embedded(connection, waiting)
        added, bits, _, _, _ = added_since(connection, since, known)
        assert sorted(ints(added)) == ints(np.sort(waiting))
        assert np.array_equal(bits, codes(matrix_of(added).astype(np.float32)))


def test_more_than_1_024_passages_waiting_below_the_codes_held_are_read_by_their_ids_without_a_code_held() -> None:
    with store_of_many(12_000) as (connection, ids):
        waiting = ids[:7700:7]
        embedded(connection, np.setdiff1d(ids, waiting))
        since, known = held(connection)
        assert (len(since.waiting), len(waiting)) == (1100, 1100)
        assert added_reach(since, known) == AddedReach(1100, since.added_from)
        embedded(connection, waiting[::2])
        added, bits, _, read, _ = added_since(connection, since, known)
        assert (read.listed, held_after(known, read.start)) == (since.waiting, 0)
        assert ints(added) == ints(waiting[::2])
        assert np.array_equal(bits, codes(matrix_of(added).astype(np.float32)))


def test_passages_waiting_beyond_those_listed_are_read_from_where_reading_costs_least() -> None:
    with store_of_many() as (connection, ids):
        failed, embedding = ids[100:1700:100], ids[1900:1990:3]
        embedded(connection, np.setdiff1d(ids, np.concatenate((failed, embedding))))
        with reading(connection) as transaction:
            since, known = codes_state(transaction, most=24), (Ascending(codes_of(transaction)[0]),)
        assert (len(since.waiting), since.added_from) == (24, embedding[8])
        far = added_reach(since, known)
        assert (far, held_after(known, far.start)) == (AddedReach(16, first(embedding)), 70)
        listing = 24 * LOOKUP_ROWS + held_after(known, ints(embedding)[8])
        assert far.listed * LOOKUP_ROWS + held_after(known, far.start) < listing
        embedded(connection, np.concatenate((failed, embedding[:20])))
        added, bits, _, read, returned = added_since(connection, since, known)
        assert (returned, len(read.listed), held_after(known, read.start)) == (106, 16, 70)
        assert ints(added) == ints(np.sort(np.concatenate((failed, embedding[:20]))))
        assert np.array_equal(bits, codes(matrix_of(added).astype(np.float32)))


def test_codes_of_chunks_made_after_every_chunk_had_one_are_read_alone() -> None:
    with store_of_many() as (connection, ids):
        embedded(connection, ids)
        since, known = held(connection)
        assert (since.waiting, since.added_from) == ((), ids[-1] + 1)
        applied(connection, [{"new.md": ("", "New", "fresh words")}])
        with reading(connection) as transaction:
            (fresh,) = [row.chunk for row in pending(transaction, 0, 10)]
        embedded(connection, np.array([fresh], np.int64))
        with reading(connection) as transaction:
            found = resident_codes_added(transaction, since, known, 1)
        assert found is not None
        assert ints(found[0]) == [fresh]


def test_vectors_replaced_or_deleted_since_are_not_only_added() -> None:
    with store_of_many() as (connection, ids):
        embedded(connection, ids[:1000])
        since, _ = held(connection)
        embedded(connection, ids[1000:1010])
        assert held(connection)[0].only_added_since(since)
        with writing(connection) as transaction:
            run(transaction, "UPDATE vectors SET vector = vector WHERE chunk = ?", (first(ids),))
        assert not held(connection)[0].only_added_since(since)
        replaced, _ = held(connection)
        applied(connection, [{"00001.md": None}])
        embedded(connection, ids[1010:1020])
        assert not held(connection)[0].only_added_since(replaced)
        assert not since.only_added_since(held(connection)[0])


def test_codes_held_below_where_the_read_starts_are_not_looked_at() -> None:
    with store_of_many() as (connection, ids):
        embedded(connection, ids[:1000])
        since, known = held(connection)
        embedded(connection, ids[1000:1010])
        below = Ascending(np.arange(1_000_000, dtype=np.int64))
        with reading(connection) as transaction:
            tracemalloc.start()
            found = resident_codes_added(transaction, since, (below, *known), 10)
            peak = tracemalloc.get_traced_memory()[1]
            tracemalloc.stop()
        assert found is not None
        assert ints(found[0]) == ints(ids[1000:1010])
        assert peak < 256 << 10
