import math
import tracemalloc
from dataclasses import dataclass
from typing import cast

import numpy as np
import pytest
from hypothesis import given
from hypothesis import strategies as st
from hypothesis.extra import numpy as hnp
from numpy.typing import NDArray

from sift import _native
from sift.domain.arrays import Ascending, ints
from sift.domain.codec.codes import (
    COPIED,
    Bits,
    Floats,
    HeldCodes,
    appended,
    bit_scores,
    code_of,
    codes,
    filled,
    filling,
    finished,
    measured,
    packed,
    rows_of,
    width_of,
)

matrices = st.integers(1, 12).flatmap(
    lambda rows: st.integers(1, 130).flatmap(
        lambda width: hnp.arrays(np.float32, (rows, width), elements=st.floats(-1, 1, width=32))
    )
)


@given(matrices)
def test_a_code_holds_a_bit_a_dimension_set_where_the_value_is_positive_in_whole_words(matrix: Floats) -> None:
    found = codes(matrix)
    width = width_of(matrix)
    assert found.dtype == np.uint8
    assert found.shape == (len(matrix), -(-width // 64) * 8)
    unpacked = np.unpackbits(found, axis=1)
    assert bool(np.array_equal(unpacked[:, :width], matrix > 0))
    assert not bool(unpacked[:, width:].any())


@given(matrices, st.data())
def test_the_distance_of_two_codes_is_the_number_of_signs_they_differ_in(matrix: Floats, data: st.DataObject) -> None:
    query = cast("Floats", data.draw(hnp.arrays(np.float32, width_of(matrix), elements=st.floats(-1, 1, width=32))))
    found, counted = measured([packed(codes(matrix))], code_of(query))
    assert found.dtype == np.uint16
    assert ints(found) == ints(np.not_equal(matrix > 0, query > 0).sum(axis=1))
    assert ints(counted) == ints(np.bincount(found, minlength=8 * width_of(codes(matrix)) + 1))


@given(matrices, st.data())
def test_bits_are_scored_as_the_query_against_their_signs(matrix: Floats, data: st.DataObject) -> None:
    query = cast("Floats", data.draw(hnp.arrays(np.float32, width_of(matrix), elements=st.floats(-1, 1, width=32))))
    signs = np.where(matrix > 0, 1.0, -1.0)
    assert bit_scores(codes(matrix), query) == pytest.approx(signs @ query, abs=1e-4)


def test_codes_of_no_rows_are_none() -> None:
    empty = packed(codes(np.zeros((0, 8), np.float32)))
    assert (codes(np.zeros((0, 8), np.float32)).shape, (empty.rows, empty.size)) == ((0, 8), (0, 8))
    found, counted = measured([empty], code_of(np.ones(8, np.float32)))
    assert (found.shape, ints(counted)) == ((0,), [0] * 65)


def test_the_codes_of_several_stores_are_scanned_in_one_and_their_rows_gathered_by_number() -> None:
    rng = np.random.default_rng(3)
    first, second = (rng.integers(0, 256, size=(rows, 16), dtype=np.uint8) for rows in (40_000, 5))
    query = rng.integers(0, 256, size=16, dtype=np.uint8)
    held = [packed(first), packed(np.zeros((0, 0), np.uint8)), packed(second)]
    found, counted = measured(held, query.view(np.uint64))
    both = np.concatenate([first, second])
    assert ints(found) == ints(np.bitwise_count(both ^ query).sum(axis=1))
    assert int(counted.sum()) == len(both)
    assert np.array_equal(rows_of(held[0], np.array([7, 0, 7])), first[[7, 0, 7]])
    with pytest.raises(ValueError, match="do not hold"):
        rows_of(held[2], np.array([5]))


def test_codes_are_filled_whole_rows_at_a_time_and_scanned_with_a_query_as_wide() -> None:
    for rows, width in ((1 << 62, 8), (-1, 8)):
        with pytest.raises((ValueError, OverflowError), match=r"more rows than memory|can't convert negative"):
            filling(rows, width)
    codes_of_two = filling(2, 8)
    with pytest.raises(ValueError, match="before all the rows"):
        finished(codes_of_two)
    for wrong in (bytes(4), bytes(24)):
        with pytest.raises(ValueError, match="part of a row"):
            filled(codes_of_two, wrong)
    filled(codes_of_two, bytes(16))
    held = finished(codes_of_two)
    assert (held.rows, held.size) == (2, 8)
    with pytest.raises(ValueError, match="before all the rows"):
        finished(codes_of_two)
    with pytest.raises(ValueError, match="whole words"):
        measured([held], np.zeros(2, np.uint64))


def test_codes_of_more_rows_than_memory_can_hold_are_refused_without_ending_the_process() -> None:
    with pytest.raises(MemoryError, match="more rows than memory can hold"):
        filling(1 << 59, 8)


@pytest.mark.parametrize("rows, size", [(400_000, 16), (3_000, 8_192)])
def test_distances_are_scanned_without_a_copy_of_the_codes(rows: int, size: int) -> None:
    rng = np.random.default_rng(5)
    bits = rng.integers(0, 256, size=(rows, size), dtype=np.uint8)
    query = rng.integers(0, 256, size=size, dtype=np.uint8)
    held = packed(bits)
    tracemalloc.start()
    found, _ = measured([held], query.view(np.uint64))
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    assert ints(found) == ints(np.bitwise_count(bits ^ query).sum(axis=1))
    assert peak < bits.nbytes / 1.5


def keys_of(rng: np.random.Generator, rows: int) -> Ascending:
    return Ascending(np.sort(rng.choice(1 << 40, rows, replace=False)))


def by_key(held: HeldCodes, keys: tuple[Ascending, ...]) -> Bits:
    every = np.concatenate([each.values for each in keys])
    return rows_of(held, np.argsort(every))


def test_codes_appended_are_scanned_and_gathered_as_if_held_whole_and_those_held_first_are_not_copied() -> None:
    rng = np.random.default_rng(11)
    first = rng.integers(0, 256, size=(300, 16), dtype=np.uint8)
    base = packed(first)
    held, keys, parts, every = base, (Ascending(np.arange(300, dtype=np.int64)),), [first], [np.arange(300)]
    for rows in (5, 3, 9, 1, 1, 40, 2, 7) * 8:
        more, key = rng.integers(0, 256, size=(rows, 16), dtype=np.uint8), keys_of(rng, rows)
        (held, keys), parts, every = appended(held, packed(more), (*keys, key)), [*parts, more], [*every, key.values]
    whole, order = np.concatenate(parts), np.argsort(np.concatenate(every))
    query = rng.integers(0, 256, size=16, dtype=np.uint8).view(np.uint64)
    assert (held.rows, held.size, held.parts[0]) == (len(whole), 16, base.parts[0])
    assert len(held.parts) <= 2 + math.log2(len(whole) - len(first))
    assert np.array_equal(by_key(held, keys), whole[order])
    mine = np.argsort(np.concatenate([each.values for each in keys]))
    assert ints(measured([held], query)[0][mine]) == ints(measured([packed(whole)], query)[0][order])
    for outside in (len(whole), -1):
        with pytest.raises(ValueError, match="do not hold"):
            rows_of(held, np.array([outside]))


def test_codes_of_another_size_or_without_a_key_a_row_are_not_appended() -> None:
    held, keys = packed(np.zeros((2, 8), np.uint8)), (Ascending(np.arange(2, dtype=np.int64)),)
    with pytest.raises(ValueError, match="8 bytes a row, not 16"):
        appended(held, packed(np.zeros((1, 16), np.uint8)), (*keys, keys[0]))
    with pytest.raises(ValueError, match="give each part its keys"):
        appended(held, packed(np.zeros((1, 8), np.uint8)), (*keys, keys[0]))


def test_an_append_makes_at_most_one_part_and_never_one_of_more_bytes_than_the_bound() -> None:
    rng = np.random.default_rng(13)
    most, size = 40 * 16, 16
    first = rng.integers(0, 256, size=(2, size), dtype=np.uint8)
    held, keys, parts = packed(first), (keys_of(rng, 2),), [first]
    every = [keys[0].values]
    for rows in (5, 3, 9, 1, 1, 40, 2, 7, 64, 4, 4, 4, 4) * 6:
        more, key = rng.integers(0, 256, size=(rows, size), dtype=np.uint8), keys_of(rng, rows)
        read = packed(more)
        grown, grown_keys = appended(held, read, (*keys, key), most)
        kept = {id(part) for part in (*held.parts, *read.parts)}
        made = [each for part, each in zip(grown.parts, grown.part_rows, strict=True) if id(part) not in kept]
        assert len(made) <= 1
        assert sum(made) * size <= most
        assert tuple(len(each.values) for each in grown_keys) == grown.part_rows
        (held, keys), parts, every = (grown, grown_keys), [*parts, more], [*every, key.values]
    whole = np.concatenate(parts)
    assert held.rows == len(whole) == sum(held.part_rows)
    assert np.array_equal(by_key(held, keys), whole[np.argsort(np.concatenate(every))])
    assert len(held.parts) <= 2 + math.log2(len(whole)) + 2 * len(whole) * size / most


@dataclass(frozen=True, slots=True)
class PeakFromPicked:
    codes: _native.Codes

    def picked(self, at: NDArray[np.int64], /) -> bytes:
        tracemalloc.reset_peak()
        return self.codes.picked(at)


def a_join_gathered(size: int) -> HeldCodes:
    one, key = packed(np.zeros((1, size), np.uint8)), Ascending(np.arange(1, dtype=np.int64))
    return appended(one, HeldCodes((*one.parts, *one.parts), (1, 1), 2, size), (key, key, key))[0]


def test_codes_joined_are_filled_beside_no_more_than_the_order_and_the_keys_of_their_rows() -> None:
    rng = np.random.default_rng(17)
    rows, size = 4 * COPIED, 8
    first, more = (packed(rng.integers(0, 256, size=(rows, size), dtype=np.uint8)) for _ in range(2))
    held, keys = appended(packed(np.zeros((1, size), np.uint8)), first, (keys_of(rng, 1), keys_of(rng, rows)))
    assert a_join_gathered(size).part_rows == (1, 2)
    peaked = cast("_native.Codes", cast("object", PeakFromPicked(more.parts[0])))
    watched = HeldCodes((peaked,), more.part_rows, more.rows, size)
    keys = (*keys, keys_of(rng, rows))
    tracemalloc.start()
    start = tracemalloc.get_traced_memory()[0]
    joined, _ = appended(held, watched, keys)
    after_picked = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    order_and_keys = (8 + 8) * 2 * rows
    owners_and_codes_of_a_batch = COPIED * (8 + 1 + size)
    picked_of_a_batch = COPIED * (8 + 8 + size)
    assert joined.part_rows == (1, 2 * rows)
    assert after_picked - start <= order_and_keys + owners_and_codes_of_a_batch + picked_of_a_batch
