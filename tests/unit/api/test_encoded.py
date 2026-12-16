import dataclasses
import json
from collections.abc import Callable
from enum import Enum, IntEnum, StrEnum
from typing import TYPE_CHECKING, Self, cast, override

import pytest
from hypothesis import example, given
from hypothesis import strategies as st

from sift.api.wire import Json, encoded
from sift.domain.text.json_values import depth
from tests.examples import more

if TYPE_CHECKING:
    from sift.api.fields import FieldValue


class Colour(StrEnum):
    RED = "red"


class Rank(IntEnum):
    FIRST = 1


class Plain(Enum):
    ONLY = ("x", [1])


class Tagged(tuple[int, int], Enum):
    __slots__ = ()

    def __new__(cls, *items: int) -> Self:
        member = tuple[int, int].__new__(cls, items)
        member._value_ = "tagged"
        return member

    @override
    def __repr__(self) -> str:
        return "<tagged>"

    BOTH = (1, 2)


@dataclasses.dataclass(frozen=True)
class Box:
    first: object
    second: object


class Opaque:
    @override
    def __repr__(self) -> str:
        return "<opaque>"


def recursively(value: object) -> Json:
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        return {
            field.name: recursively(cast("object", getattr(value, field.name))) for field in dataclasses.fields(value)
        }
    if isinstance(value, Enum):
        return cast("Json", value.value)
    if isinstance(value, tuple | list):
        return [recursively(each) for each in cast("tuple[object, ...]", value)]
    if isinstance(value, dict):
        return {str(key): recursively(each) for key, each in cast("dict[object, object]", value).items()}
    if value is None or isinstance(value, str | int | float):
        return value
    raise TypeError(f"{value!r} has no JSON")


def outcome(encode: Callable[[object], Json], value: object) -> tuple[str, str]:
    try:
        return "json", json.dumps(encode(value))
    except TypeError as error:
        return "error", str(error)


SCALARS = st.one_of(
    st.none(),
    st.booleans(),
    st.integers(),
    st.floats(allow_nan=False, allow_infinity=False),
    st.text(),
    st.sampled_from([Colour.RED, Rank.FIRST, Plain.ONLY, Tagged.BOTH]),
    st.just(Opaque()),
)


def containers(inner: st.SearchStrategy[object]) -> st.SearchStrategy[object]:
    return st.one_of(
        st.lists(inner),
        st.tuples(inner, inner),
        st.dictionaries(st.one_of(st.text(max_size=3), st.integers(0, 3)), inner, max_size=4),
        st.builds(Box, inner, inner),
    )


VALUES = st.recursive(SCALARS, containers, max_leaves=25)


@given(VALUES)
@example({1: "a", "1": ("b",), 2: [Colour.RED]})
@example({"1": ("b", [1]), 1: "a"})
@example({"1": "a", 1: ("b",), "2": 0})
@example([Box(Opaque(), [object()]), Box(1, 2)])
@example([Tagged.BOTH])
@example(Box)
@more(200)
def test_a_value_is_encoded_as_the_recursive_definition_says_or_refused_as_it_says(value: object) -> None:
    assert outcome(encoded, value) == outcome(recursively, value)


def test_encoding_follows_the_nesting_of_a_value_not_the_stack_of_the_interpreter() -> None:
    deepest: object = ["end"]
    for level in range(20_000):
        deepest = Box(deepest, 1) if level % 2 else {"in": deepest}
    assert depth(cast("FieldValue", encoded(deepest))) == 20_001


@pytest.mark.parametrize(
    "value, said",
    [(object(), "has no JSON"), ([1, [2, {"k": Opaque()}]], "<opaque> has no JSON"), (Box(1, {3, 4}), "has no JSON")],
)
def test_what_has_no_json_is_refused_wherever_it_lies(value: object, said: str) -> None:
    with pytest.raises(TypeError, match=said):
        encoded(value)
