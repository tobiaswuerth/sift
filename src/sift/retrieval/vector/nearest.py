from collections.abc import Callable, Sequence
from dataclasses import dataclass
from typing import NamedTuple

import numpy as np
from numpy.typing import NDArray

from sift.api.ids import ChunkId
from sift.domain.arrays import Ascending, Ids, Mask, ascending, distinct, floats, ints, last, read_only
from sift.domain.codec.codes import (
    MOST_BITS,
    Floats,
    Halves,
    HeldCodes,
    appended,
    bit_scores,
    code_bytes,
    code_of,
    measured,
    rows_of,
)
from sift.retrieval.allowed import AllowedChunks

MOST_RESCORED = 1000
SHORTLIST = 10
SCAN_SHARE = 0.2
MARGIN = 1.25

type ExactRead = Callable[[int, Ids], tuple[Ids, Halves]]


@dataclass(frozen=True, slots=True)
class Reads:
    exact: ExactRead
    allowed: Sequence[AllowedChunks | None] = ()


@dataclass(eq=False, frozen=True, slots=True)
class Coded:
    id_parts: tuple[Ascending, ...]
    codes: HeldCodes
    width: int


class Near(NamedTuple):
    chunk: ChunkId
    score: float


@dataclass(eq=False, frozen=True, slots=True)
class Candidates:
    ids: Ids
    owners: Ids
    rows: Ids


def _coded(id_parts: tuple[Ascending, ...], codes: HeldCodes, width: int) -> Coded:
    if codes.rows and not (0 < width <= MOST_BITS and codes.size == code_bytes(width)):
        raise ValueError(f"codes of {width:,} dimensions are {code_bytes(width)} bytes each: code them so")
    return Coded(id_parts, codes, width)


def _parts_of(ids: Ids, codes: HeldCodes) -> tuple[Ascending, ...]:
    if codes.rows != len(ids):
        raise ValueError("codes hold a row a chunk: code them so")
    held = read_only(ids)
    return tuple(Ascending(each) for each in np.split(held, np.cumsum(codes.part_rows)[:-1]))


def coded(ids: Ids, codes: HeldCodes, width: int) -> Coded:
    return _coded(_parts_of(ids, codes), codes, width)


def grown(held: Coded, ids: Ids, codes: HeldCodes) -> Coded:
    together, id_parts = appended(held.codes, codes, (*held.id_parts, *_parts_of(ids, codes)))
    return _coded(id_parts, together, held.width)


def _grouped(parts: Ids, count: int) -> Ids:
    return np.argsort(parts.astype(np.min_scalar_type(count)), kind="stable").astype(np.int64, copy=False)


@dataclass(frozen=True, slots=True, eq=False)
class Measured:
    distance: NDArray[np.uint16]
    id_parts: tuple[Ids, ...]
    sizes: tuple[int, ...]
    counted: Ids

    @property
    def total(self) -> int:
        return len(self.distance)

    @property
    def within(self) -> Ids:
        occupied = np.flatnonzero(self.counted)
        return np.cumsum(self.counted[: last(occupied) + 1 if len(occupied) else 1])

    def owners(self, at: Ids) -> Ids:
        return np.searchsorted(np.cumsum(self.sizes), at, side="right").astype(np.int64)

    def rows(self, at: Ids) -> Ids:
        starts = np.concatenate([np.zeros(1, np.int64), np.cumsum(self.sizes)[:-1]])
        return at - starts[self.owners(at)]

    def ids(self, at: Ids) -> Ids:
        if len(self.id_parts) == 1:
            return self.id_parts[0][at]
        lengths = np.array([len(part) for part in self.id_parts], np.int64)
        ends = np.cumsum(lengths)
        parts = np.searchsorted(ends, at, side="right")
        rows = at - (ends - lengths)[parts]
        bounds = np.cumsum(np.bincount(parts, minlength=len(lengths)))
        found = np.empty(len(at), np.int64)
        for part, mine in zip(self.id_parts, np.split(_grouped(parts, len(lengths)), bounds)[:-1], strict=True):
            found[mine] = part[rows[mine]]
        return found


def _measured(held: Sequence[Coded], query: Floats) -> Measured:
    distance, counted = measured([each.codes for each in held], code_of(query))
    id_parts = tuple(part.values for each in held for part in each.id_parts)
    return Measured(distance, id_parts, tuple(each.codes.rows for each in held), counted)


def _candidates(found: Measured, at: Ids) -> Candidates:
    return Candidates(found.ids(at), found.owners(at), found.rows(at))


def _nearest_of(found: Measured, among: Ids | None, want: int) -> Candidates:
    distance = found.distance if among is None else found.distance[among]
    if len(distance) <= want:
        return _candidates(found, np.arange(len(distance)) if among is None else among)
    within = found.within if among is None else np.cumsum(np.bincount(distance))
    cutoff = int(np.searchsorted(within, want))
    close = np.flatnonzero(distance <= cutoff)
    at = close if among is None else among[close]
    return _candidates(found, at[np.lexsort((found.ids(at), distance[close]))[:want]])


def _let(found: Measured, chosen: Ids, allowed: Sequence[AllowedChunks | None]) -> Mask:
    let = np.ones(len(chosen), np.bool_)
    owners = found.owners(chosen)
    for store, each in enumerate(allowed):
        mine = np.flatnonzero(np.equal(owners, store))
        if each is not None and len(mine):
            let[mine] = each.checked(found.ids(chosen[mine]))
    return let


def _listed(held: Sequence[Coded], found: Measured, allowed: Sequence[AllowedChunks | None]) -> Ids:
    let = np.ones(found.total, np.bool_)
    start = 0
    for store, each in enumerate(allowed):
        size = found.sizes[store]
        if each is not None and size:
            listed = each.listed()
            let[start : start + size] = np.concatenate([np.isin(part.values, listed) for part in held[store].id_parts])
        start += size
    return np.flatnonzero(let)


def _passing(held: Sequence[Coded], found: Measured, want: int, allowed: Sequence[AllowedChunks | None]) -> Ids:
    within = found.within
    counts = ints(within)
    kept: list[Ids] = [np.zeros(0, np.int64)]
    passed, low, n = 0, 0, want
    while n <= SCAN_SHARE * found.total:
        high = int(np.searchsorted(within, n))
        band = np.flatnonzero(
            np.logical_and(np.greater_equal(found.distance, low), np.less_equal(found.distance, high))
        )
        let = _let(found, band, allowed)
        kept.append(band[let])
        passed, checked, low = passed + int(let.sum()), counts[high], high + 1
        if passed >= want or low >= len(within):
            return np.concatenate(kept)
        n = max(2 * checked, checked + int((want - passed) * checked / max(passed, 1) * MARGIN))
    return _listed(held, found, allowed)


def _shortlist(held: Sequence[Coded], query: Floats, want: int, reads: Reads) -> Candidates:
    found = _measured(held, query)
    allowed = reads.allowed
    among = _passing(held, found, want, allowed) if any(each is not None for each in allowed) else None
    return _nearest_of(found, among, want)


def _by_bits(held: Sequence[Coded], query: Floats, short: Candidates, want: int) -> Candidates:
    if len(short.ids) <= want:
        return short
    scores = np.empty(len(short.ids), np.float32)
    for store, each in enumerate(held):
        mine = np.equal(short.owners, store)
        if mine.any():
            scores[mine] = bit_scores(rows_of(each.codes, short.rows[mine]), query)
    best = np.lexsort((short.ids, -scores))[:want]
    return Candidates(short.ids[best], short.owners[best], short.rows[best])


def _refuse(held: Sequence[Coded], query: Floats, k: int) -> None:
    if k < 0:
        raise ValueError(f"{k} nearest were asked for: ask for none or more")
    if query.ndim != 1 or not bool(np.isfinite(query).all()):
        raise ValueError("the query is not one vector of finite numbers: embed it again")
    if any(each.codes.rows and each.width != len(query) for each in held):
        raise ValueError(f"the query has {len(query):,} dimensions, unlike the vectors: embed it with their model")


def nearest(
    held: Sequence[Coded], query: Floats, k: int, reads: Reads, rescore: int = MOST_RESCORED
) -> tuple[Near, ...]:
    _refuse(held, query, k)
    if not k:
        return ()
    want = max(rescore, k)
    chosen = _by_bits(held, query, _shortlist(held, query, SHORTLIST * want, reads), want)
    found: list[Ids] = [np.zeros(0, np.int64)]
    scored: list[Floats] = [np.zeros(0, np.float32)]
    for store in ints(distinct(ascending(chosen.owners)).values):
        ids, rows = reads.exact(store, np.sort(chosen.ids[chosen.owners == store]))
        found.append(ids)
        scored.append(rows.astype(np.float32) @ query if len(ids) else np.zeros(0, np.float32))
    ids, scores = np.concatenate(found), np.concatenate(scored)
    order = np.lexsort((ids, -scores))[:k]
    paired = zip(ints(ids[order]), floats(scores[order]), strict=True)
    return tuple(Near(ChunkId(chunk), score) for chunk, score in paired)
