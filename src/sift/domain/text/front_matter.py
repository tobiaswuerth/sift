import re
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from dataclasses import dataclass
from enum import Enum, auto
from types import MappingProxyType
from typing import NamedTuple, cast

from sift.api.fields import Fields, FieldValue
from sift.api.outside_json import deeper_than
from sift.domain.text.json_values import MOST_DEPTH, composed_names, depth, inside, json_value
from sift.domain.text.links import WIKILINK, WIKILINK_OPENS, Link, in_line

BLOCK = re.compile(r"\A---[ \t]*\r?\n(?:(.*?)\r?\n)??---[ \t]*(?:\r?\n|\Z)", re.DOTALL)
LIST_ITEM = re.compile(r"[ \t]*-[ \t]+(.*)")
AT_THE_MARGIN = frozenset({"-", "]", "}", "],", "},"})
BLOCK_SCALAR = re.compile(r"([|>])[+-]?[1-9]?[+-]?(?:[ \t]+#.*)?")
CLOSERS = frozenset({"", "]", "}"})
MOST_FLOW_NESTING = 32
FIRST_INNER_LINE = 2
QUOTES = frozenset({"'", '"'})


@dataclass(frozen=True, slots=True)
class FrontMatter:
    fields: Fields
    inner: str
    inner_start: int
    end: int
    lost: bool = False


@dataclass(frozen=True, slots=True)
class Brackets:
    depth: int = 0
    quote: str | None = None
    at_item_start: bool = True


class Kind(Enum):
    PLAIN = auto()
    TEXT = auto()
    QUOTED = auto()
    LIST = auto()
    SCALAR = auto()
    FOLDED = auto()
    FLOW = auto()


@dataclass(frozen=True, slots=True)
class Entry:
    key: str
    value: str
    kind: Kind


def read_on(text: str, state: Brackets) -> Brackets:
    level, quote, at_item_start = state.depth, state.quote, state.at_item_start
    for character in text:
        if quote:
            quote = None if character == quote else quote
        elif character in "\"'" and at_item_start:
            quote = character
        elif character in "[{":
            level += 1
        elif character in "]}":
            level -= 1
        at_item_start = character in "[{," or (at_item_start and character.isspace())
    return Brackets(level, quote, at_item_start)


def flow_items(text: str) -> list[str] | None:
    items: list[str] = []
    level, quote, start, at_item_start = 0, None, 1, True
    for index, character in enumerate(text):
        if quote:
            quote = None if character == quote else quote
        elif character in QUOTES and at_item_start:
            quote = character
        elif character in "[{":
            level += 1
        elif character in "]}":
            level -= 1
            if not level and index < len(text) - 1:
                return None
        elif character == "," and level == 1:
            items.append(text[start:index])
            start = index + 1
        at_item_start = character in "[{," or (at_item_start and character.isspace())
    if level or quote:
        return None
    return [*items, text[start:-1]]


def value_read(text: str) -> FieldValue:
    if WIKILINK.fullmatch(text):
        return text
    try:
        return json_value(text)
    except ValueError:
        listed = None if deeper_than(text, MOST_FLOW_NESTING) else _flow_list(text)
        return _unquoted(text) if listed is None else listed


def _inside_words(text: str, quote: str) -> bool:
    return all(
        0 < at < len(text) - 1 and text[at - 1].isalnum() and text[at + 1].isalnum()
        for at, each in enumerate(text)
        if each == quote
    )


def _unquoted(text: str) -> str:
    first = text[:1]
    if first not in QUOTES:
        return text
    if len(text) > 1 and text.endswith(first):
        inner = text[1:-1]
        return inner.replace(first * 2, first) if _inside_words(inner.replace(first * 2, ""), first) else text
    return text[1:] if _inside_words(text[1:], first) else text


def _flow_list(text: str) -> list[FieldValue] | None:
    if not (text.startswith("[") and text.endswith("]")):
        return None
    items = flow_items(text)
    return None if items is None else [value_read(item.strip()) for item in items if item.strip()]


def _quote_end(text: str, quote: str) -> int | None:
    at = 1
    while at < len(text):
        if quote == '"' and text[at] == "\\":
            at += 2
        elif text[at] != quote:
            at += 1
        elif quote == "'" and text[at + 1 : at + 2] == quote:
            at += 2
        else:
            return at
    return None


def _kind(written: str) -> Kind:
    if not written:
        return Kind.LIST
    if mark := BLOCK_SCALAR.fullmatch(written):
        return Kind.FOLDED if mark.group(1) == ">" else Kind.SCALAR
    if written[:1] in "[{" and written[-1:] in "[{," and read_on(written, Brackets()).depth > 0:
        return Kind.FLOW
    if written[0] in QUOTES:
        return Kind.QUOTED if _quote_end(written, written[0]) is None else Kind.PLAIN
    return Kind.PLAIN if written[0] in "[{" else Kind.TEXT


def _quoted_key(token: str) -> str:
    if token[0] == "'":
        return token[1:-1].replace("''", "'")
    try:
        return cast("str", json_value(token))
    except ValueError:
        return token[1:-1]


def _key_and_written(line: str) -> tuple[str, str] | None:
    end = _quote_end(line, line[0]) if line[:1] in QUOTES else None
    if end is not None and (after := line[end + 1 :].lstrip()).startswith(":"):
        return _quoted_key(line[: end + 1]), after[1:]
    key, colon, written = line.partition(":")
    return (key.strip(), written) if colon else None


def _key_line(line: str) -> Entry | None:
    split = _key_and_written(line)
    if split is None or not split[0].strip() or line[0].isspace() or line[0] == "#":
        return None
    written = split[1].strip()
    return Entry(split[0], written, _kind(written))


def _indented_or_blank(line: str) -> bool:
    return line[:1].isspace() or not line.strip()


def _continues_text(line: str) -> bool:
    return not line.strip() or (line[0].isspace() and line.lstrip()[0] != "#")


def _continues_flow(line: str) -> bool:
    return line[:1].isspace() or line.strip().rstrip(",") in CLOSERS


def _is_item(line: str) -> bool:
    return LIST_ITEM.match(line) is not None


def _takes_none(_line: str) -> bool:
    return False


TAKES: Mapping[Kind, Callable[[str], bool]] = MappingProxyType(
    {
        Kind.PLAIN: _takes_none,
        Kind.TEXT: _continues_text,
        Kind.QUOTED: _indented_or_blank,
        Kind.LIST: _is_item,
        Kind.SCALAR: _indented_or_blank,
        Kind.FOLDED: _indented_or_blank,
        Kind.FLOW: _continues_flow,
    }
)


class OwnedLine(NamedTuple):
    key: str | None
    written: str


@dataclass(frozen=True, slots=True)
class Entries:
    found: dict[str, tuple[Entry, list[str]]]
    lost: bool
    held: tuple[OwnedLine, ...]


def _is_aside(line: str) -> bool:
    return not line.strip() or line.lstrip().startswith("#")


def _nested_under(current: tuple[Entry, list[str]] | None, line: str) -> str | None:
    return current[0].key if current is not None and not current[1] and line[:1].isspace() else None


def _is_nested_key(line: str) -> bool:
    text = line.strip()
    if text[:1] in QUOTES:
        end = _quote_end(text, text[0])
        return end is not None and text[end + 1 :].lstrip().startswith(":")
    state = Brackets()
    for at, character in enumerate(text):
        if character == ":" and at and state.depth <= 0 and text[at + 1 : at + 2] in {"", " ", "\t"}:
            return True
        state = read_on(character, state)
    return False


def _starts_value(current: tuple[Entry, list[str]] | None, line: str) -> Entry | None:
    if current is None or current[0].kind is not Kind.LIST or current[1]:
        return None
    written = line.strip()
    owned = _is_aside(line) or written in AT_THE_MARGIN or _is_nested_key(line)
    if not line[:1].isspace() or owned:
        return None
    return Entry(current[0].key, written, _kind(written))


def _complete(entry: Entry, line: str, brackets: Brackets) -> bool:
    if entry.kind is Kind.FLOW:
        return brackets.depth <= 0
    return entry.kind is Kind.QUOTED and _quote_end(line, entry.value[0]) is not None


def entries(lines: Iterable[str]) -> Entries:
    found: dict[str, tuple[Entry, list[str]]] = {}
    current: tuple[Entry, list[str]] | None = None
    brackets, lost = Brackets(), False
    held: list[OwnedLine] = []
    for line in lines:
        if current is not None and TAKES[current[0].kind](line):
            current[1].append(line)
            held.append(OwnedLine(current[0].key, line))
            if current[0].kind is Kind.FLOW:
                brackets = read_on(line.strip(), brackets)
            if _complete(current[0], line, brackets):
                current = None
            continue
        started = _starts_value(current, line)
        if started:
            current = found[started.key] = (started, [])
            brackets = read_on(started.value, Brackets()) if started.kind is Kind.FLOW else Brackets()
            held.append(OwnedLine(started.key, line))
            continue
        if current is not None and current[0].kind is not Kind.LIST:
            current = None
        if started := _key_line(line):
            current = found[started.key] = (started, [])
            brackets = read_on(started.value, Brackets()) if started.kind is Kind.FLOW else Brackets()
        lost = lost or not (started or _is_aside(line))
        held.append(OwnedLine(started.key, started.value) if started else OwnedLine(_nested_under(current, line), line))
    return Entries(found, lost, tuple(held))


def block_scalar(lines: Sequence[str], *, folded: bool) -> str:
    kept = [line.rstrip() for line in lines]
    indent = min((len(line) - len(line.lstrip()) for line in kept if line), default=0)
    text = "\n".join(line[indent:] for line in kept).strip("\n")
    if not folded:
        return text
    return "\n".join(" ".join(paragraph.split()) for paragraph in re.split(r"\n{2,}", text))


type ParsedPair = tuple[FieldValue, FieldValue]


def _run_on(first: str, lines: Sequence[str]) -> str:
    break_ = "\\n" if first[:1] == '"' else "\n"
    text, breaks = first, 0
    for line in (each.strip() for each in lines):
        if line:
            text += (break_ * breaks or " ") + line
        breaks = 0 if line else breaks + 1
    return text


def _plain(entry: Entry, below: Sequence[str]) -> ParsedPair:
    text = _run_on(entry.value, below)
    return value_read(text), text


def _items(_entry: Entry, below: Sequence[str]) -> ParsedPair:
    written = [found.group(1).strip() for line in below if (found := LIST_ITEM.match(line))]
    return ([value_read(text) for text in written] if written else None), written


def _scalar(_entry: Entry, below: Sequence[str]) -> ParsedPair:
    text = block_scalar(below, folded=False)
    return text, text


def _folded(_entry: Entry, below: Sequence[str]) -> ParsedPair:
    text = block_scalar(below, folded=True)
    return text, text


def _flow(entry: Entry, below: Sequence[str]) -> ParsedPair:
    joined = " ".join(filter(None, [entry.value, *(line.strip() for line in below)]))
    text = joined if read_on(joined, Brackets()).depth <= 0 else entry.value
    return value_read(text), text


PARSE: Mapping[Kind, Callable[[Entry, Sequence[str]], ParsedPair]] = MappingProxyType(
    {
        Kind.PLAIN: _plain,
        Kind.TEXT: _plain,
        Kind.QUOTED: _plain,
        Kind.LIST: _items,
        Kind.SCALAR: _scalar,
        Kind.FOLDED: _folded,
        Kind.FLOW: _flow,
    }
)


def _shallow_enough(found: FieldValue, written: FieldValue) -> FieldValue:
    if depth(found) <= MOST_DEPTH:
        return found
    pairs = zip(inside(found) or (), inside(written) or (), strict=True)
    return [item if depth(item) < MOST_DEPTH else text for item, text in pairs]


def _fields_of(read: Entries, block: str) -> dict[str, FieldValue]:
    parsed = {key: PARSE[entry.kind](entry, below) for key, (entry, below) in read.found.items()}
    if block.count("[") + block.count("{") < MOST_DEPTH:
        return {key: found for key, (found, _) in parsed.items()}
    return {key: _shallow_enough(found, written) for key, (found, written) in parsed.items()}


def _in_mapping(line: str) -> bool:
    key, colon, _ = line.partition(":")
    if not line.strip() or line[0].isspace() or line[0] == "#" or line.rstrip() in AT_THE_MARGIN:
        return True
    return bool(LIST_ITEM.match(line) or (colon and key))


def front_matter(text: str) -> FrontMatter | None:
    found = BLOCK.match(text)
    if found is None or not all(map(_in_mapping, (found.group(1) or "").split("\n"))):
        return None
    inner = found.group(1) or ""
    start = found.start(1) if found.group(1) is not None else found.end()
    read = entries(inner.split("\n"))
    return FrontMatter(_fields_of(read, inner), inner, start, found.end(), read.lost)


def front_matter_links(found: FrontMatter) -> Iterator[Link]:
    read = entries(found.inner.split("\n"))
    named = composed_names(read.found)
    for number, (key, written) in enumerate(read.held, FIRST_INNER_LINE):
        if WIKILINK_OPENS in written and not written.lstrip().startswith("#"):
            yield from in_line(written, number, None if key is None else named[key])
