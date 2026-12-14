import re
from functools import cache
from typing import cast

MEDIA = ("image_token", "video_token", "audio_token", "boi_token", "eoi_token", "boa_token", "eoa_token")
APART = " "


def _attribute(holder: object, name: str) -> object:
    found: object = getattr(holder, name, None)
    return found


def _strings(found: object) -> tuple[str, ...]:
    if isinstance(found, str):
        return (found,)
    if isinstance(found, list | tuple):
        return tuple(each for each in cast("list[object] | tuple[object, ...]", found) if isinstance(each, str))
    return ()


def processor_of(module: object) -> object:
    return _attribute(module, "processor")


def markers(processor: object) -> frozenset[str]:
    tokenizer = _attribute(processor, "tokenizer") or processor
    named = [_attribute(holder, name) for holder in (processor, tokenizer) for name in MEDIA]
    found = (*_strings(_attribute(tokenizer, "all_special_tokens")), *(m for each in named for m in _strings(each)))
    return frozenset(marker for marker in found if len(marker) > 1)


@cache
def _pattern(found: frozenset[str]) -> re.Pattern[str]:
    return re.compile("|".join(map(re.escape, found)))


def _apart(marker: re.Match[str]) -> str:
    return f"{marker[0][0]}{APART}{marker[0][1:]}"


def as_text(texts: list[str], found: frozenset[str]) -> list[str]:
    if not found:
        return texts
    pattern = _pattern(found)
    return [pattern.sub(_apart, text) for text in texts]
