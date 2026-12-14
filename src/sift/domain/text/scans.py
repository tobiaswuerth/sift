import math
from collections.abc import Sequence
from dataclasses import replace
from enum import Enum

from sift.domain.errors import DamagedError
from sift.domain.text.chunks import chunks
from sift.domain.text.markdown import heading
from sift.domain.text.notes import Document, storable, title_field

MOST_PAGES = 500
MOST_SLOW_PAGES = 50
PAGES_AT_ONCE = 32
DPI, LONGEST, SHORTEST = 200, 1540, 28
POINTS_AN_INCH = 72
LOOP_LINES = 10
LOOP_CHARACTERS, LOOP_PERIOD = 400, 60
LOOP_TOKENS, LOOP_TOKEN_PERIOD = 256, 64
PAGES_APART = "\n\n"
OCR_FIELD = "ocr"


class OcrSetting(Enum):
    OFF = "off"
    ON = "on"


SIFT_2_WITHOUT_A_GPU = "auto"
SKIPPED_UNDER = frozenset({OcrSetting.OFF.value, SIFT_2_WITHOUT_A_GPU})


def page_scale(width: float, height: float) -> float:
    longest = max(width, height)
    scale = min(DPI / POINTS_AN_INCH, LONGEST / longest)
    while math.ceil(longest * scale) > LONGEST:
        scale = math.nextafter(scale, 0)
    return scale


def worth_reading(width: int, height: int, darkest: int, lightest: int) -> bool:
    return min(width, height) >= SHORTEST and darkest < lightest


def _repeated_tail(items: Sequence[object], length: int, longest: int) -> tuple[int, int] | None:
    tail = items[-length:]
    if len(tail) < length:
        return None
    period = next((each for each in range(1, longest + 1) if tail[each:] == tail[:-each]), None)
    if period is None:
        return None
    start = len(items) - length
    while start > 0 and items[start - 1] == items[start - 1 + period]:
        start -= 1
    return start, period


def tokens_looping(tokens: Sequence[int]) -> bool:
    return _repeated_tail(tokens, LOOP_TOKENS, LOOP_TOKEN_PERIOD) is not None


def without_token_loop(tokens: Sequence[int]) -> list[int]:
    found = _repeated_tail(tokens, LOOP_TOKENS, LOOP_TOKEN_PERIOD)
    return list(tokens if found is None else tokens[: found[0] + found[1]])


def _last_lines(text: str, count: int) -> list[str]:
    found: list[str] = []
    end = len(text)
    while end >= 0 and len(found) < count:
        start = text.rfind("\n", 0, end) + 1
        if line := text[start:end].strip():
            found.append(line)
        end = start - 1
    return found


def looping(text: str) -> bool:
    last = _last_lines(text, LOOP_LINES)
    repeated = _repeated_tail(text, LOOP_CHARACTERS, LOOP_PERIOD) is not None
    return (len(last) == LOOP_LINES and len(set(last)) == 1) or repeated


def _runs(lines: Sequence[str]) -> list[list[int]]:
    filled = [at for at, line in enumerate(lines) if line.strip()]
    runs: list[list[int]] = []
    for at in filled:
        if runs and lines[runs[-1][0]].strip() == lines[at].strip():
            runs[-1].append(at)
        else:
            runs.append([at])
    return runs


def without_loop(text: str) -> str:
    if found := _repeated_tail(text, LOOP_CHARACTERS, LOOP_PERIOD):
        start, period = found
        text = text[: start + period]
    lines = text.rstrip().split("\n")
    dropped = {at for run in _runs(lines) if len(run) >= LOOP_LINES for at in range(run[0] + 1, run[-1] + 1)}
    return "\n".join(line for at, line in enumerate(lines) if at not in dropped)


def read_scan(scan: Document, pages: Sequence[str], model: str) -> Document | None:
    text = storable(PAGES_APART.join(page.strip() for page in pages if page.strip()))
    if not text:
        return None
    title = title_field(scan.fields) or heading(text) or scan.title
    fields = {**scan.fields, OCR_FIELD: model}
    return replace(scan, title=storable(title), fields=fields, text=text, chunks=chunks(text))


def reads_skipped(now: OcrSetting, skipped_under: str | None) -> bool:
    if skipped_under is None:
        return False
    if skipped_under not in SKIPPED_UNDER:
        said = f"the store holds a scan left unread under SIFT_OCR {skipped_under!r}, which this sift knows not"
        raise DamagedError(said)
    return now is OcrSetting.ON
