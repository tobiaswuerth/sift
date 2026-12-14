from pathlib import Path
from typing import TYPE_CHECKING, cast

import pytest
import torch
from PIL import Image
from transformers import LightOnOcrForConditionalGeneration, LightOnOcrProcessor

from sift.domain.text.scans import LONGEST
from sift.inference.ocr_cuda import Flash
from sift.inference.ocr_engine import EAGER, Engine, Net, OcrParts, PageRead, Prompting, Runner, Stops, as_is
from sift.inference.ocr_plan import SlotLayout, longest_prompt
from sift.inference.ocr_slots import Kernel
from tests.scripted_ocr import SPECIAL, STOP, page, scripted
from tests.tiny_ocr import PAGES, recomputed, tiny_ocr
from tests.varlen import reference

if TYPE_CHECKING:
    from collections.abc import Callable

STEPS = 41
EVERY_TOKEN = Stops(frozenset(), frozenset(), most_new=STEPS, check=8)


@pytest.fixture(scope="module")
def tiny(tmp_path_factory: pytest.TempPathFactory) -> Path:
    return tiny_ocr(tmp_path_factory.mktemp("tiny-ocr"))


@pytest.fixture(scope="module")
def wanted(tiny: Path) -> list[tuple[int, ...]]:
    return [tuple(recomputed(tiny, page, STEPS)) for page in PAGES]


def layout(tiny: Path, kernel: Kernel | None, stops: Stops = EVERY_TOKEN) -> SlotLayout:
    net = cast("Callable[..., Net]", LightOnOcrForConditionalGeneration.from_pretrained)(tiny, dtype=torch.float32)
    prompting = cast("Callable[..., Prompting]", LightOnOcrProcessor.from_pretrained)(tiny)
    parts = OcrParts(net, prompting, "cpu", torch.float32)
    return SlotLayout(parts, stops, longest_prompt(parts), kernel)


def read(engine: Engine, pages: tuple[Image.Image, ...]) -> dict[int, PageRead]:
    waiting, found = list(enumerate(pages)), dict[int, PageRead]()
    while waiting or engine.active:
        for slot in engine.free():
            if waiting:
                engine.start(slot, *waiting.pop(0))
        found.update((each.key, each) for each in engine.advance())
    return found


WARMING = Runner(as_is, lambda steps: (steps(), steps(), steps)[-1])


@pytest.mark.parametrize("runner", [EAGER, WARMING], ids=["eager", "warmed"])
@pytest.mark.parametrize("kernel", [None, Flash(reference)], ids=["attention", "flash"])
def test_pages_read_together_are_read_as_each_alone_recomputed_from_scratch(
    tiny: Path, wanted: list[tuple[int, ...]], kernel: Kernel | None, runner: Runner
) -> None:
    found = read(layout(tiny, kernel).engine(2, runner), PAGES)
    assert [found[at].tokens for at in range(len(PAGES))] == wanted


def test_a_slot_a_page_left_reads_the_next_page_as_if_it_were_new(tiny: Path, wanted: list[tuple[int, ...]]) -> None:
    engine = layout(tiny, None).engine(1, EAGER)
    found = read(engine, (*PAGES, PAGES[0]))
    assert [found[at].tokens for at in sorted(found)] == [*wanted, wanted[0]]
    assert sorted(found) == [0, 1, 2]
    assert engine.free() == [0]


def test_pages_cleared_midway_leave_their_slots_to_pages_read_whole(tiny: Path, wanted: list[tuple[int, ...]]) -> None:
    engine = layout(tiny, None).engine(2, EAGER)
    for slot, each in enumerate(PAGES):
        engine.start(slot, slot, each)
    assert engine.advance() == []
    engine.clear()
    assert (engine.active, engine.free()) == (False, [0, 1])
    found = read(engine, PAGES)
    assert [found[at].tokens for at in range(len(PAGES))] == wanted


STOPPING = {30: SPECIAL, SPECIAL: 32, 32: STOP}
LOOPING = {40: 41, 41: 42, 42: 43, 43: 41}
ROUNDING = {50 + at: 50 + (at + 1) % 70 for at in range(70)}
MOST_NEW = 400


def test_a_page_ends_at_its_first_stop_and_keeps_none_of_the_special_tokens() -> None:
    found = read(scripted(STOPPING, MOST_NEW).engine(1, EAGER), (page(30),))
    assert found[0] == PageRead(0, (32,), looped=False)


def test_a_page_whose_tokens_repeat_ends_early_marked_and_cut_to_one_round() -> None:
    engine = scripted(LOOPING, MOST_NEW).engine(1, EAGER)
    engine.start(0, 0, page(40))
    rounds, found = 0, list[PageRead]()
    while engine.active:
        found += engine.advance()
        rounds += 1
    assert found == [PageRead(0, (41, 42, 43), looped=True)]
    assert rounds * 8 < MOST_NEW


def test_more_pages_than_slots_wait_for_one_and_each_is_read_whole() -> None:
    pages = (page(30), page(40), page(50), page(30), page(40))
    found = read(scripted({**STOPPING, **LOOPING, **ROUNDING}, MOST_NEW).engine(2, EAGER), pages)
    assert sorted(found) == list(range(len(pages)))
    assert [found[at].tokens[:3] for at in range(len(pages))] == [
        (32,),
        (41, 42, 43),
        (51, 52, 53),
        (32,),
        (41, 42, 43),
    ]


@pytest.mark.parametrize("most_new", range(STEPS, STEPS + 8))
def test_a_page_with_the_longest_prompt_runs_to_the_most_new_tokens_within_its_slot(tiny: Path, most_new: int) -> None:
    stops = Stops(frozenset(), frozenset(), most_new=most_new, check=8)
    (only,) = read(layout(tiny, None, stops).engine(1, EAGER), (Image.new("RGB", (LONGEST, LONGEST)),)).values()
    assert len(only.tokens) == 1 + 8 * -(-(most_new - 1) // 8)


def test_a_slot_left_idle_while_another_reads_page_after_page_stays_within_its_room(
    tiny: Path, wanted: list[tuple[int, ...]]
) -> None:
    engine = layout(tiny, None).engine(2, EAGER)
    assert [read(engine, PAGES[:1])[0].tokens for _ in range(4)] == [wanted[0]] * 4
    assert engine.free() == [0, 1]


@pytest.mark.parametrize("most_new", range(393, 402))
def test_a_page_that_neither_stops_nor_repeats_ends_at_the_first_check_past_the_most_new_tokens(most_new: int) -> None:
    (only,) = read(scripted(ROUNDING, most_new).engine(1, EAGER), (page(50),)).values()
    assert len(only.tokens) == 1 + 8 * -(-(most_new - 1) // 8)
    assert (only.tokens[:3], only.looped) == ((51, 52, 53), False)
