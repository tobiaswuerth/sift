import json
from collections.abc import Iterator
from dataclasses import dataclass

from sift.api.wire import Json

INDENT = "  "


@dataclass(slots=True)
class _Printing:
    entries: Iterator[tuple[str | None, Json]]
    close: str
    inside: str
    outside: str
    first: bool = True


def _opened(value: Json, level: int) -> _Printing | None:
    inside, outside = "\n" + INDENT * (level + 1), "\n" + INDENT * level
    if isinstance(value, dict) and value:
        return _Printing(iter(value.items()), "}", inside, outside)
    if isinstance(value, list) and value:
        return _Printing(((None, each) for each in value), "]", inside, outside)
    return None


def _written(value: Json) -> str:
    if isinstance(value, list):
        return "[]"
    if isinstance(value, dict):
        return "{}"
    return json.dumps(value, ensure_ascii=False, allow_nan=False)


def _placed(value: Json, out: list[str], stack: list[_Printing]) -> None:
    opened = _opened(value, len(stack))
    if opened is None:
        out.append(_written(value))
        return
    out.append("{" if isinstance(value, dict) else "[")
    stack.append(opened)


def pretty_json(value: Json) -> str:
    out, stack = list[str](), list[_Printing]()
    _placed(value, out, stack)
    while stack:
        top = stack[-1]
        entry = next(top.entries, None)
        if entry is None:
            _ = stack.pop()
            out.append(top.outside + top.close)
            continue
        key, item = entry
        out.append(("" if top.first else ",") + top.inside + ("" if key is None else _written(key) + ": "))
        top.first = False
        _placed(item, out, stack)
    return "".join(out)
