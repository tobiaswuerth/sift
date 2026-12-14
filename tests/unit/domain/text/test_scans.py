import math
from dataclasses import replace
from types import MappingProxyType

import pytest
from hypothesis import given
from hypothesis import strategies as st

from sift.domain.errors import DamagedError
from sift.domain.text.notes import note
from sift.domain.text.scans import (
    DPI,
    LONGEST,
    LOOP_LINES,
    LOOP_TOKEN_PERIOD,
    LOOP_TOKENS,
    OCR_FIELD,
    POINTS_AN_INCH,
    SHORTEST,
    OcrSetting,
    looping,
    page_scale,
    read_scan,
    reads_skipped,
    tokens_looping,
    without_loop,
    without_token_loop,
    worth_reading,
)

A4 = (595.2, 841.92)


@given(st.floats(1, 20_000), st.floats(1, 20_000))
def test_a_page_is_pictured_no_longer_than_the_longest_side_though_the_renderer_rounds_its_sides_up(
    width: float, height: float
) -> None:
    longest = max(width, height)
    pictured = math.ceil(longest * page_scale(width, height))
    assert min(LONGEST, math.ceil(longest * DPI / POINTS_AN_INCH)) - 1 <= pictured <= LONGEST


def test_pages_are_pictures_as_the_model_was_trained_on() -> None:
    width, height = A4
    scale = page_scale(width, height)
    assert (round(width * scale), round(height * scale)) == (1089, 1540)
    assert (round(144 * page_scale(144, 96)), round(96 * page_scale(144, 96))) == (400, 267)


@pytest.mark.parametrize(
    "text, loops",
    [
        ("# Form\n\n" + "Datum:\n" * 9, False),
        ("# Form\n\n" + "Datum:\n" * 10, True),
        ("# Form\n\n" + "Datum:\n\n" * 10, True),
        ("x" * 399, False),
        ("Text. " + "ab" * 200, True),
        ("Text. " + "Lorem ipsum dolor sit amet. " * 15, True),
        ("The real page: no loop at all, as most pages read.\n" * 3, False),
        (" ".join(str(n) for n in range(200)), False),
        ("", False),
    ],
)
def test_a_loop_is_told_from_text(text: str, *, loops: bool) -> None:
    assert looping(text) is loops


def test_a_loop_is_cut_to_one_of_its_lines() -> None:
    text = "# Lieferschein\n\n| Pos | Menge |\n" + "| 1 | 2 |\n" * 12
    assert without_loop(text) == "# Lieferschein\n\n| Pos | Menge |\n| 1 | 2 |"
    assert without_loop("Line\nLine\nOther") == "Line\nLine\nOther"
    assert without_loop("Text. " + "ab" * 300) == "Text. ab"


def _split_looping(text: str) -> bool:
    lines = [line.strip() for line in text.split("\n") if line.strip()]
    return len(lines) >= LOOP_LINES and len(set(lines[-LOOP_LINES:])) == 1


@given(st.lists(st.sampled_from(["a", "b", "", " a", "a "]), max_size=30).map("\n".join))
def test_the_lines_of_a_loop_are_told_from_the_end_as_from_the_whole_page(text: str) -> None:
    assert looping(text) is _split_looping(text)


@pytest.mark.parametrize(
    "now, skipped_under, again",
    [
        (OcrSetting.ON, "off", True),
        (OcrSetting.ON, "auto", True),
        (OcrSetting.OFF, "off", False),
        (OcrSetting.OFF, "auto", False),
        (OcrSetting.ON, None, False),
    ],
)
def test_a_file_whose_scan_was_skipped_by_ocr_off_or_by_sift_2_for_want_of_a_gpu_is_read_again_once_ocr_is_on(
    now: OcrSetting, skipped_under: str | None, *, again: bool
) -> None:
    assert reads_skipped(now, skipped_under) is again


def test_a_scan_skipped_under_a_setting_sift_knows_not_is_damage() -> None:
    with pytest.raises(DamagedError, match="'sometimes'"):
        reads_skipped(OcrSetting.ON, "sometimes")


@pytest.mark.parametrize(
    "width, height, darkest, lightest, worth",
    [
        (1089, 1540, 0, 255, True),
        (SHORTEST, SHORTEST, 254, 255, True),
        (SHORTEST - 1, 1540, 0, 255, False),
        (1540, 2, 0, 255, False),
        (1089, 1540, 255, 255, False),
        (1089, 1540, 0, 0, False),
    ],
)
def test_a_page_is_worth_reading_only_if_the_model_can_take_it_and_it_holds_more_than_one_colour(
    width: int, height: int, darkest: int, lightest: int, *, worth: bool
) -> None:
    assert worth_reading(width, height, darkest, lightest) is worth


def test_a_scan_read_takes_its_text_its_title_from_its_property_or_heading_and_names_the_model() -> None:
    scan = replace(note(b"", "scan.pdf"), title="scan", text="", chunks=())
    found = read_scan(scan, ["# Lieferschein\n\nPos 1", "", "  Seite 2 "], "owner/model")
    assert found is not None
    assert (found.title, found.text, found.fields[OCR_FIELD]) == (
        "Lieferschein",
        "# Lieferschein\n\nPos 1\n\nSeite 2",
        "owner/model",
    )
    assert [chunk.start for chunk in found.chunks][:1] == [0]
    titled = replace(scan, fields=MappingProxyType({"title": "Delivery note"}))
    assert (read_scan(titled, ["# Lieferschein"], "m") or scan).title == "Delivery note"
    assert (read_scan(scan, ["plain words"], "m") or titled).title == "scan"
    assert read_scan(scan, ["", "  \n"], "m") is None


def test_tokens_that_repeat_one_period_over_their_last_stretch_loop_and_are_cut_to_one_period() -> None:
    period = [5, 6, 7]
    looped = [1, 2, 3, *period * (LOOP_TOKENS // len(period) + 1)]
    assert tokens_looping(looped)
    assert without_token_loop(looped) == [1, 2, 3, *period]


def test_tokens_repeat_in_a_loop_of_up_to_64_and_over_the_last_256() -> None:
    assert tokens_looping(list(range(64)) * 4)
    assert not tokens_looping(list(range(65)) * 4)
    assert not tokens_looping([0, *[7] * 255])
    assert tokens_looping([0, *[7] * 256])


def test_tokens_too_few_or_with_too_long_a_period_do_not_loop_and_stay_whole() -> None:
    short = [9] * (LOOP_TOKENS - 1)
    long_period = list(range(LOOP_TOKEN_PERIOD + 1)) * (LOOP_TOKENS // LOOP_TOKEN_PERIOD + 1)
    assert not tokens_looping(short)
    assert not tokens_looping(long_period)
    assert without_token_loop(short) == short
    assert without_token_loop(long_period) == long_period


@given(st.lists(st.integers(0, 3), max_size=40), st.lists(st.integers(0, 3), min_size=1, max_size=LOOP_TOKEN_PERIOD))
def test_a_token_loop_is_cut_where_its_period_first_began_and_keeps_one_period(
    before: list[int], period: list[int]
) -> None:
    looped = before + period * (LOOP_TOKENS // len(period) + 2)
    kept = without_token_loop(looped)
    assert tokens_looping(looped)
    assert not tokens_looping(kept)
    assert looped[: len(kept)] == kept
    assert len(kept) <= len(before) + len(period)
