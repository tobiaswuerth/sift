from collections.abc import Sequence
from dataclasses import dataclass
from typing import cast

import numpy as np
from numpy.typing import NDArray

from sift import _native
from sift.domain.arrays import Ascending, Ids, ints, read_only

type Floats = NDArray[np.float32]
type Halves = NDArray[np.float16]
type Bits = NDArray[np.uint8]
type Words = NDArray[np.uint64]
type Distances = NDArray[np.uint16]

WORD_BYTES = 8
COPIED = 65_536
MOST_JOINED_BYTES = 64 << 20
MOST_BITS = int(np.iinfo(np.uint16).max)
BYTE_BITS = read_only(np.unpackbits(np.arange(256, dtype=np.uint8)[:, None], axis=1).astype(np.float32))


def width_of(values: NDArray[np.generic]) -> int:
    return cast("int", values.shape[1])


def code_bytes(width: int) -> int:
    return -(-width // (8 * WORD_BYTES)) * WORD_BYTES


def codes(matrix: Floats) -> Bits:
    packed = np.packbits(matrix > 0, axis=1)
    pad = code_bytes(width_of(matrix)) - width_of(packed)
    return np.pad(packed, ((0, 0), (0, pad))) if pad else packed


def words(bits: Bits) -> Words:
    return np.ascontiguousarray(bits).view(np.uint64)


def code_of(query: Floats) -> Words:
    return words(codes(query.reshape(1, -1))).reshape(-1)


@dataclass(frozen=True, slots=True, eq=False)
class CodesFilling:
    native: _native.Filling
    rows: int
    size: int


@dataclass(frozen=True, slots=True, eq=False)
class HeldCodes:
    parts: tuple[_native.Codes, ...]
    part_rows: tuple[int, ...]
    rows: int
    size: int


def filling(rows: int, size: int) -> CodesFilling:
    return CodesFilling(_native.Filling(rows, size), rows, size)


def filled(made: CodesFilling, more: bytes) -> None:
    made.native.extend(more)


def finished(made: CodesFilling) -> HeldCodes:
    return HeldCodes((_native.Codes(made.native),), (made.rows,), made.rows, made.size)


def packed(bits: Bits) -> HeldCodes:
    made = filling(len(bits), width_of(bits))
    filled(made, np.ascontiguousarray(bits).tobytes())
    return finished(made)


def measured(held: Sequence[HeldCodes], query: Words) -> tuple[Distances, Ids]:
    parts = [part for each in held for part in each.parts]
    found, counted = _native.scanned_codes(parts, np.ascontiguousarray(query).tobytes())
    return np.frombuffer(found, np.uint16), np.asarray(counted, np.int64)


def rows_of(held: HeldCodes, at: Ids) -> Bits:
    starts = np.cumsum(np.array((0, *held.part_rows[:-1]), np.int64))
    offsets = ints(starts)
    owners = np.searchsorted(starts, at, side="right") - 1
    found = np.empty((len(at), held.size), np.uint8)
    for part in ints(np.unique(owners)):
        mine = np.equal(owners, part)
        picked = held.parts[part].picked(np.ascontiguousarray(at[mine] - offsets[part], np.int64))
        found[mine] = np.frombuffer(picked, np.uint8).reshape(-1, held.size)
    return found


def _gathered(held: HeldCodes, order: Ids) -> _native.Codes:
    made = filling(len(order), held.size)
    for start in range(0, len(order), COPIED):
        filled(made, rows_of(held, order[start : start + COPIED]).tobytes())
    return finished(made).parts[0]


def _joining(rows: Sequence[int], size: int, most: int) -> int:
    joined = 0
    for count, each in enumerate(reversed(rows)):
        if count and (each > joined or (joined + each) * size > most):
            return count
        joined += each
    return len(rows)


def _tail(held: HeldCodes, count: int) -> HeldCodes:
    rows = held.part_rows[-count:]
    return HeldCodes(held.parts[-count:], rows, sum(rows), held.size)


def _keyed(held: HeldCodes, keys: Sequence[Ascending]) -> None:
    if tuple(len(each.values) for each in keys) != held.part_rows:
        raise ValueError("the codes are kept in the order of a key a row, part by part: give each part its keys")


def _ordered(keys: Sequence[Ascending]) -> tuple[Ids, Ascending]:
    joined = np.concatenate([each.values for each in keys])
    order = np.argsort(joined, kind="stable")
    return order, Ascending(read_only(joined[order]))


def appended(
    held: HeldCodes, more: HeldCodes, keys: Sequence[Ascending], most: int = MOST_JOINED_BYTES
) -> tuple[HeldCodes, tuple[Ascending, ...]]:
    if more.size != held.size:
        raise ValueError(f"the codes held are {held.size} bytes a row, not {more.size}: code them alike")
    rows = (*held.part_rows, *more.part_rows)
    both = HeldCodes((*held.parts, *more.parts), rows, held.rows + more.rows, held.size)
    _keyed(both, keys)
    count = _joining(rows[1:], held.size, most)
    if count <= 1:
        return both, tuple(keys)
    order, ordered = _ordered(keys[-count:])
    kept = len(rows) - count
    part = _gathered(_tail(both, count), order)
    codes = HeldCodes((*both.parts[:kept], part), (*rows[:kept], len(order)), both.rows, both.size)
    return codes, (*keys[:kept], ordered)


def bit_scores(bits: Bits, query: Floats) -> Floats:
    width = width_of(bits)
    padded = np.zeros(8 * width, np.float32)
    padded[: len(query)] = query
    table = cast("Floats", padded.reshape(width, 8) @ BYTE_BITS.T)
    ones = table[np.arange(width), bits].sum(axis=1)
    return 2 * ones - float(padded.sum())
