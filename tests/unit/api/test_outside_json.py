import pytest
from hypothesis import given
from hypothesis import strategies as st

from sift.api.outside_json import MOST_ANSWER_DEPTH, OutsideJsonError, deeper_than, read_outside_json

MOST = 4


def _nested(levels: int) -> bytes:
    return b"[" * levels + b"]" * levels


def test_json_is_read_as_json_is_whatever_its_size_while_it_nests_no_deeper_than_asked() -> None:
    assert read_outside_json(b'{"a": [1, 2.5, "x", null, true, {"b": []}]}', MOST) == {
        "a": [1, 2.5, "x", None, True, {"b": []}]
    }
    assert read_outside_json('["\N{LATIN SMALL LETTER E WITH ACUTE}"]', MOST) == ["\N{LATIN SMALL LETTER E WITH ACUTE}"]
    assert read_outside_json(_nested(MOST), MOST) == [[[[]]]]
    assert read_outside_json(_nested(MOST_ANSWER_DEPTH), MOST_ANSWER_DEPTH) is not None


@pytest.mark.parametrize(
    "raw, said",
    [
        (_nested(MOST + 1), f"is nested more than {MOST} deep"),
        (b'{"a": {"b": {"c": {"d": {"e": 1}}}}}', f"is nested more than {MOST} deep"),
        (_nested(200_000), f"is nested more than {MOST} deep"),
        (b'{"a": NaN}', "holds NaN, which is no JSON number"),
        (b"[Infinity]", "holds Infinity, which is no JSON number"),
        (b"[-Infinity]", "holds -Infinity, which is no JSON number"),
        (b'{"a": 1e400}', "holds 1e400, which is no JSON number"),
        (b'{"a": 1, "a": 2}', "gives the key 'a' twice"),
        (b'[{"k": 1, "k": 1}]', "gives the key 'k' twice"),
    ],
)
def test_json_nested_too_deep_or_holding_what_is_no_number_or_a_key_twice_is_refused_saying_what(
    raw: bytes, said: str
) -> None:
    with pytest.raises(OutsideJsonError) as refused:
        read_outside_json(raw, MOST)
    assert refused.value.refusal == said


def test_a_number_or_key_in_a_refusal_is_cut_short() -> None:
    with pytest.raises(OutsideJsonError) as number:
        read_outside_json(b"[" + b"9" * 400 + b".0e400]", MOST)
    with pytest.raises(OutsideJsonError) as key:
        read_outside_json(b'{"' + b"k" * 400 + b'": 1, "' + b"k" * 400 + b'": 2}', MOST)
    assert (number.value.refusal, key.value.refusal) == (
        f"holds {'9' * 40}, which is no JSON number",
        f"gives the key {'k' * 40!r} twice",
    )


@pytest.mark.parametrize("raw", [b"", b"{not json", b'{"a": }', b"\xff", b'{"a": "\xff"}', b'["unfinished'])
def test_what_is_no_json_is_refused_without_a_refusal_of_a_guard(raw: bytes) -> None:
    with pytest.raises(OutsideJsonError) as refused:
        read_outside_json(raw, MOST)
    assert refused.value.refusal is None
    assert isinstance(refused.value, ValueError)
    assert str(refused.value)


def test_a_json_text_is_read_as_one_given_in_bytes() -> None:
    assert read_outside_json('{"a": 1}', MOST) == read_outside_json(b'{"a": 1}', MOST) == {"a": 1}


def nested_deeper_one_character_at_a_time(text: str, most: int) -> bool:
    level, in_string, escaped = 0, False, False
    for character in text:
        if escaped:
            escaped = False
        elif in_string:
            escaped, in_string = character == "\\", character != '"'
        elif character == '"':
            in_string = True
        elif character in "[{":
            level += 1
            if level > most:
                return True
        elif character in "]}":
            level -= 1
    return False


@given(st.text(st.sampled_from('[]{}"\\a \n'), max_size=60), st.integers(0, 6))
def test_the_depth_of_a_text_is_told_as_reading_it_one_character_at_a_time_tells_it(text: str, most: int) -> None:
    assert deeper_than(text, most) is nested_deeper_one_character_at_a_time(text, most)


@pytest.mark.parametrize("text", ['["[[[[["]', '["\\"[[[[["]', '"[[[[[', '"\\', "[]" * 10])
def test_brackets_inside_strings_finished_or_not_are_no_nesting(text: str) -> None:
    assert not deeper_than(text, 4)


@pytest.mark.parametrize("text", ['["\\\\"[[[[[]]]]]', "[[[[["])
def test_brackets_after_a_string_or_outside_any_are_nesting(text: str) -> None:
    assert deeper_than(text, 4)
