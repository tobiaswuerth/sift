from dataclasses import dataclass
from typing import override

import numpy as np
import pytest

from sift.api.errors import InternalError
from sift.domain.codec.postings import HeldBlock
from sift.domain.codec.shape import SHAPE, shaped
from sift.domain.errors import DamagedError
from sift.domain.query.expressions import NOTHING, And, Not, Or, Phrase, Prefix, Term
from sift.domain.rank.pruned import (
    AND,
    LEAF,
    NOT,
    OR,
    ExactPlan,
    LeafPlan,
    NodePlan,
    ScoringPlan,
    SegmentPlan,
    nodes_of,
    scored,
)

a, b, c = Term("a"), Phrase(("b", "c")), Prefix("d")
NONE = np.zeros(0, np.int64)
ONE_WORD = (NodePlan(LEAF, 0, ()),)
LENGTHS_OF_PLACE_40 = [(0, 0)]


def test_a_query_is_told_to_the_compiled_search_as_its_parts_each_after_those_under_it() -> None:
    told = nodes_of(Or((And((a, b)), Not(c, a))), (a, b, c))
    assert told == [
        NodePlan(LEAF, 0, ()),
        NodePlan(LEAF, 1, ()),
        NodePlan(AND, 0, (0, 1)),
        NodePlan(LEAF, 2, ()),
        NodePlan(LEAF, 0, ()),
        NodePlan(NOT, 0, (3, 4)),
        NodePlan(OR, 0, (2, 5)),
    ]


def test_nothing_is_never_searched_for() -> None:
    with pytest.raises(ValueError, match="nothing is searched for"):
        nodes_of(NOTHING, ())


class Unread:
    def read_blocks(self, wanted: list[tuple[int, int]], /) -> list[HeldBlock]:
        raise AssertionError(wanted)

    def read_lengths(self, wanted: list[tuple[int, int]], /) -> list[bytes]:
        raise AssertionError(wanted)

    def offered(self, places: bytes, scores: bytes, /) -> tuple[float, int]:
        raise AssertionError(places, scores)

    def out_of_time(self) -> bool:
        raise AssertionError


@dataclass(frozen=True, slots=True)
class LengthsGiven(Unread):
    rows: list[bytes]

    @override
    def read_lengths(self, wanted: list[tuple[int, int]], /) -> list[bytes]:
        assert wanted == LENGTHS_OF_PLACE_40
        return self.rows


@dataclass(frozen=True, slots=True)
class LengthsRaising(Unread):
    error: Exception

    @override
    def read_lengths(self, wanted: list[tuple[int, int]], /) -> list[bytes]:
        assert wanted == LENGTHS_OF_PLACE_40
        raise self.error


def one_word_at(place: int, last: int) -> ScoringPlan:
    exact = [ExactPlan(np.array([place], np.int64), np.array([1], np.int64), 0)]
    segments = [SegmentPlan(0, last, NONE, None)]
    return ScoringPlan(
        segments, [], [LeafPlan(exact, [], 1.0, 1.0)], ONE_WORD, (1.0, shaped(SHAPE), 16, 4096), (0.0, 0)
    )


def planned_with(nodes: tuple[NodePlan, ...], shape: tuple[int, int, int, int], first: int) -> ScoringPlan:
    return ScoringPlan([], [], [LeafPlan([], [], 1.0, 1.0)], nodes, (1.0, shape, first, 4096), (0.0, 0))


@pytest.mark.parametrize(
    "plan, said",
    [
        (planned_with((NodePlan(9, 0, ()),), shaped(SHAPE), 16), "a part of no kind a search knows"),
        (planned_with((NodePlan(NOT, 0, (0,)),), shaped(SHAPE), 16), "a part of no kind a search knows"),
        (planned_with((NodePlan(LEAF, 1, ()),), shaped(SHAPE), 16), "with leaves it does not hold"),
        (planned_with(ONE_WORD, (0, 0, 0, 0), 16), "a shape's blocks"),
        (planned_with(ONE_WORD, shaped(SHAPE), 0), "batches it does not hold"),
    ],
    ids=["no kind", "a not of one part", "a leaf it does not hold", "a shape no index has", "no batch"],
)
def test_a_search_planned_with_what_the_compiled_search_cannot_hold_fails_as_a_fault_of_sift(
    plan: ScoringPlan, said: str
) -> None:
    with pytest.raises(InternalError, match=said) as raised:
        scored(plan, Unread())
    assert raised.value.remedy.startswith("report it")


def test_reads_that_give_other_than_the_compiled_search_asked_for_fail_as_a_fault_of_sift() -> None:
    with pytest.raises(InternalError, match="other than it asked for") as raised:
        scored(one_word_at(40, 63), LengthsGiven([]))
    assert raised.value.remedy.startswith("report it")


@pytest.mark.parametrize(
    "plan, reads, said",
    [
        (one_word_at(40, 15), Unread(), "outside its segments"),
        (one_word_at(40, 63), LengthsGiven([b"\x01\x02\x03"]), "does not unpack"),
    ],
    ids=["a passage outside its segments", "lengths that do not unpack"],
)
def test_a_keyword_index_the_compiled_search_finds_damaged_is_said_to_be_damaged(
    plan: ScoringPlan, reads: Unread, said: str
) -> None:
    with pytest.raises(DamagedError, match=said):
        scored(plan, reads)


@pytest.mark.parametrize("error", [ValueError("a sift bug"), LookupError("a sift bug")], ids=["value", "lookup"])
def test_an_error_raised_in_what_the_compiled_search_asks_of_python_comes_back_as_it_was(error: Exception) -> None:
    with pytest.raises(type(error)) as raised:
        scored(one_word_at(40, 63), LengthsRaising(error))
    assert raised.value is error
