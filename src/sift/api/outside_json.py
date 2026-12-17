import json
import math
import re
from typing import NoReturn, cast

MOST_ANSWER_DEPTH = 1_024
SHOWN_CHARACTERS = 40
STRINGS = re.compile(r'"[^"\\]*(?:\\.[^"\\]*)*(?:"|\\?\Z)', re.DOTALL)
UNBRACKETED = re.compile(r"[^\[\]{}]+")
ESCAPED_SURROGATE = re.compile(r"\\u[dD][89a-fA-F]")
LONE_SURROGATE = re.compile("[\ud800-\udfff]")


class OutsideJsonError(ValueError):
    def __init__(self, problem: str, refusal: str | None = None) -> None:
        super().__init__(problem)
        self.refusal: str | None = refusal


def deeper_than(text: str, most: int) -> bool:
    if text.count("[") + text.count("{") <= most:
        return False
    level = 0
    for character in UNBRACKETED.sub("", STRINGS.sub("", text)):
        level += 1 if character in "[{" else -1
        if level > most:
            return True
    return False


def _no_number(name: str) -> NoReturn:
    shown = name[:SHOWN_CHARACTERS]
    raise OutsideJsonError(f"{shown} is no JSON number", f"holds {shown}, which is no JSON number")


def _whole(text: str) -> int:
    try:
        return int(text)
    except ValueError:
        digits = len(text.lstrip("-"))
        said = f"a number of {digits:,} digits"
        raise OutsideJsonError(f"{said} is too long", f"holds {said}, which is more than this sift reads") from None


def _finite(text: str) -> float:
    number = float(text)
    if not math.isfinite(number):
        _no_number(text)
    return number


def _given_once(pairs: list[tuple[str, object]]) -> dict[str, object]:
    held = dict[str, object]()
    for key, value in pairs:
        if key in held:
            shown = key[:SHOWN_CHARACTERS]
            raise OutsideJsonError(f"the key {shown!r} is given twice", f"gives the key {shown!r} twice")
        held[key] = value
    return held


def _text(raw: bytes | str) -> str:
    try:
        return raw if isinstance(raw, str) else raw.decode()
    except UnicodeDecodeError as error:
        raise OutsideJsonError(str(error)) from None


def read_outside_json(raw: bytes | str, most_depth: int) -> object:
    text = _text(raw)
    if deeper_than(text, most_depth):
        said = f"nested more than {most_depth} deep"
        raise OutsideJsonError(said, f"is {said}")
    try:
        return cast(
            "object",
            json.loads(
                text, parse_int=_whole, parse_float=_finite, parse_constant=_no_number, object_pairs_hook=_given_once
            ),
        )
    except OutsideJsonError:
        raise
    except ValueError as error:
        raise OutsideJsonError(str(error)) from None


def _holds_half_a_pair(value: object) -> bool:
    todo = [value]
    while todo:
        held = todo.pop()
        if isinstance(held, str):
            if LONE_SURROGATE.search(held):
                return True
        elif isinstance(held, dict):
            todo.extend(cast("dict[str, object]", held))
            todo.extend(cast("dict[str, object]", held).values())
        elif isinstance(held, list):
            todo.extend(cast("list[object]", held))
    return False


def read_outside_answer(raw: bytes | str) -> object:
    text = _text(raw)
    read = read_outside_json(text, MOST_ANSWER_DEPTH)
    if ESCAPED_SURROGATE.search(text) and _holds_half_a_pair(read):
        raise OutsideJsonError("holds half a surrogate pair", "holds half a surrogate pair")
    return read
