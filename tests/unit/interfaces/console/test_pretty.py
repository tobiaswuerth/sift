import json

import pytest
from hypothesis import example, given
from hypothesis import strategies as st

from sift.api.wire import Json
from sift.interfaces.console.pretty import pretty_json
from tests.examples import more

SCALARS = st.one_of(
    st.none(),
    st.booleans(),
    st.integers(),
    st.floats(allow_nan=False, allow_infinity=False),
    st.text(),
)
VALUES: st.SearchStrategy[Json] = st.recursive(
    SCALARS,
    lambda inner: st.one_of(st.lists(inner, max_size=4), st.dictionaries(st.text(max_size=4), inner, max_size=4)),
    max_leaves=25,
)


def as_dumps_writes(value: Json) -> str:
    return json.dumps(value, ensure_ascii=False, indent=2, allow_nan=False)


@given(VALUES)
@example([])
@example({})
@example({"a": [], "b": {}, "c": [[], {}], "d": "\N{LATIN SMALL LETTER E WITH ACUTE}\n"})
@example(["\ud800", 1.5e300, -0.0, 10**30])
@more(200)
def test_json_is_laid_out_as_the_json_module_lays_it_out_with_two_spaces(value: Json) -> None:
    assert pretty_json(value) == as_dumps_writes(value)


@pytest.mark.parametrize("value", [float("nan"), float("inf"), [1, {"k": -float("inf")}]])
def test_a_number_json_has_no_text_for_is_refused_as_the_json_module_refuses_it(value: Json) -> None:
    with pytest.raises(ValueError, match="not JSON compliant"):
        pretty_json(value)


def test_json_nested_deeper_than_the_stack_of_the_interpreter_is_laid_out() -> None:
    levels = 5_000
    shown = pretty_json({"k": [{"j": 1}]})
    deep: Json = []
    for _ in range(levels):
        deep = [deep]
    laid = pretty_json(deep).splitlines()
    assert (shown, len(laid), laid[levels], laid[-1]) == (
        as_dumps_writes({"k": [{"j": 1}]}),
        2 * levels + 1,
        " " * 2 * levels + "[]",
        "]",
    )
