import json
from dataclasses import dataclass
from typing import cast

from sift.api.collections import TitleFrom
from sift.domain.text.records import NO_CHOICE, Chosen


@dataclass(frozen=True, slots=True)
class Choices:
    title_from: TitleFrom = TitleFrom.HEADING
    follow_links: bool = False
    records: Chosen = NO_CHOICE
    agents: bool = True


DEFAULT_CHOICES = Choices()


def choices_json(choices: Choices) -> str:
    records = choices.records
    chosen = {"id_field": records.id, "title_field": records.title, "text_fields": list(records.text)}
    flags = {"follow_links": choices.follow_links, "agents": choices.agents}
    return json.dumps({"title_from": choices.title_from.value, **flags, **chosen})


def _named(value: object, key: str) -> str | None:
    if value is None or isinstance(value, str):
        return value
    raise TypeError(f"{key} is no text")


def _names(value: object) -> tuple[str, ...]:
    held = cast("list[object]", value) if isinstance(value, list) else None
    if held is None or not all(isinstance(each, str) for each in held):
        raise TypeError("text_fields is no list of texts")
    return tuple(each for each in held if isinstance(each, str))


def _flag(value: object, key: str) -> bool:
    if not isinstance(value, bool):
        raise TypeError(f"{key} is neither true nor false")
    return value


def choices_of(written: str) -> Choices:
    read = cast("object", json.loads(written))
    if not isinstance(read, dict):
        raise TypeError("they are no mapping")
    document = cast("dict[str, object]", read)
    records = Chosen(
        _named(document.get("id_field"), "id_field"),
        _named(document.get("title_field"), "title_field"),
        _names(document.get("text_fields", [])),
    )
    return Choices(
        title_from=TitleFrom(document.get("title_from", TitleFrom.HEADING.value)),
        follow_links=_flag(document.get("follow_links", False), "follow_links"),
        records=records,
        agents=_flag(document.get("agents", True), "agents"),
    )
