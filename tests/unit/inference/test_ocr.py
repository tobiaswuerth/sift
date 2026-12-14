import io
import weakref
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import cast, override

import pytest
import torch
from PIL import Image

from sift.api.errors import ModelUnavailableError
from sift.domain.text.scans import SHORTEST
from sift.inference.accelerator import CPU, Device
from sift.inference.hub import OCR_MODEL, PINNED
from sift.inference.loading import ocr_module
from sift.inference.ocr import (
    CHECK,
    NEW_TOKENS,
    RETRY_PENALTY,
    Generating,
    Ocr,
    OcrReading,
    Processing,
    ends_of,
    let_go,
    loaded_ocr,
    ocr_device,
    pages_text,
    stops,
)
from sift.inference.ocr_engine import EAGER, PageRead, prompted
from sift.inference.ocr_plan import CPU_SLOTS
from tests.scripted_ocr import SPECIAL, STOP, page, scripted
from tests.tiny_ocr import PAGES, recomputed, tiny_ocr

GPU = Device("cuda", torch.bfloat16)
STOPPING = {30: SPECIAL, SPECIAL: 32, 32: STOP}
LOOPING = {40: 41, 41: 42, 42: 43, 43: 41}
FOLLOWING = {**STOPPING, **LOOPING}
PROMPT = (1, 2, 3)
ROUNDS = 50
STEPS = 12


@dataclass(slots=True)
class FakeProcessor:
    def apply_chat_template(
        self, conversation: Sequence[Mapping[str, object]], **options: object
    ) -> Mapping[str, torch.Tensor]:
        assert options == {"add_generation_prompt": True, "tokenize": True, "return_dict": True, "return_tensors": "pt"}
        ((part,),) = [cast("list[dict[str, Image.Image]]", message["content"]) for message in conversation]
        picture = part["image"]
        return {
            "input_ids": torch.tensor([PROMPT]),
            "pixel_values": torch.zeros(1, 1),
            "image_sizes": torch.tensor([[picture.height, picture.width]]),
        }

    def decode(self, ids: torch.Tensor | Sequence[int], /, *, skip_special_tokens: bool) -> str:
        assert skip_special_tokens is True
        return " ".join(f"word{int(each)}" for each in ids if int(each))


@dataclass(slots=True)
class FakeModel:
    again: tuple[int, ...] = (41, 42, 43, 8, 9)
    device: str = "cpu"
    penalties: list[float | None] = field(default_factory=list[float | None])

    def to(self, device: str, /) -> "FakeModel":
        self.device = device
        return self

    def eval(self) -> "FakeModel":
        return self

    def generate(self, **inputs: object) -> torch.Tensor:
        assert (inputs["do_sample"], inputs["max_new_tokens"]) == (False, NEW_TOKENS)
        assert torch.equal(cast("torch.Tensor", inputs["input_ids"]), torch.tensor([PROMPT]))
        self.penalties.append(cast("float | None", inputs.get("repetition_penalty")))
        return torch.tensor([[*PROMPT, *self.again, 0]])


@dataclass(slots=True)
class Counted:
    reading: OcrReading
    started: list[int] = field(default_factory=list[int])
    full: bool = False
    full_after: int = 0
    working: list["weakref.ref[torch.Tensor]"] = field(default_factory=list["weakref.ref[torch.Tensor]"])

    @property
    def active(self) -> bool:
        return self.reading.active

    def free(self) -> list[int]:
        return self.reading.free()

    def start(self, slot: int, key: int, image: Image.Image) -> None:
        if self.full and len(self.started) >= self.full_after:
            held = torch.zeros(4)
            self.working.append(weakref.ref(held))
            raise torch.OutOfMemoryError("CUDA out of memory. Tried to allocate 3.00 GiB")
        self.started.append(key)
        self.reading.start(slot, key, image)

    def advance(self) -> list[PageRead]:
        return self.reading.advance()

    def clear(self) -> None:
        self.reading.clear()


def counted(slots: int = 2) -> Counted:
    return Counted(scripted(FOLLOWING, 400).engine(slots, EAGER))


def ocr_of(model: FakeModel, reading: OcrReading) -> Ocr:
    return Ocr(model, FakeProcessor(), CPU, reading)


def png(picture: Image.Image) -> bytes:
    held = io.BytesIO()
    picture.save(held, "PNG")
    return held.getvalue()


def marked(first: int) -> bytes:
    picture = page(first)
    picture.paste("black", (0, 10, 4, 20))
    return png(picture)


def test_pages_are_read_together_as_the_words_the_model_makes_of_them() -> None:
    model, reading = FakeModel(), counted()
    assert pages_text(ocr_of(model, reading), [marked(30)] * 3) == ["word32"] * 3
    assert (reading.started, model.penalties) == ([0, 1, 2], [])


def test_a_page_that_loops_is_read_again_with_a_repetition_penalty_and_keeps_the_longer() -> None:
    model = FakeModel()
    assert pages_text(ocr_of(model, counted()), [marked(40)]) == ["word41 word42 word43 word8 word9"]
    assert model.penalties == [RETRY_PENALTY]


@dataclass(slots=True)
class SameWords(FakeProcessor):
    @override
    def decode(self, ids: torch.Tensor | Sequence[int], /, *, skip_special_tokens: bool) -> str:
        assert skip_special_tokens is True
        return " ".join("la" for each in ids if int(each) >= ROUNDS)


def test_a_page_whose_text_repeats_though_its_tokens_do_not_is_read_again_with_a_repetition_penalty() -> None:
    model = FakeModel(again=(8, 9))
    reading = Counted(scripted({ROUNDS + at: ROUNDS + (at + 1) % 70 for at in range(70)}, 400).engine(1, EAGER))
    assert pages_text(Ocr(model, SameWords(), CPU, reading), [marked(ROUNDS)]) == ["la"]
    assert model.penalties == [RETRY_PENALTY]


def test_a_loop_the_second_reading_does_not_better_is_cut() -> None:
    model = FakeModel(again=(41,))
    assert pages_text(ocr_of(model, counted()), [marked(40)]) == ["word41 word42 word43"]


def _thin() -> Image.Image:
    picture = Image.new("RGB", (SHORTEST - 1, 1540), "white")
    picture.paste("black", (0, 100, 1, 200))
    return picture


@pytest.mark.parametrize("picture", [page(30), _thin()], ids=["blank", "thin"])
def test_a_page_of_one_colour_or_too_thin_for_the_model_is_no_text_the_model_is_not_asked(picture: Image.Image) -> None:
    reading = counted()
    assert pages_text(ocr_of(FakeModel(), reading), [png(picture), marked(30)]) == ["", "word32"]
    assert reading.started == [0]


def test_a_model_out_of_memory_on_a_page_is_unavailable_saying_so_its_device_emptied_for_the_next() -> None:
    emptied: list[bool] = []
    full = counted()
    full.full, full.full_after = True, 1
    with pytest.raises(ModelUnavailableError, match="ran out of memory on the cpu"):
        pages_text(
            ocr_of(FakeModel(), full), [marked(30)] * 2, {"cpu": lambda: emptied.append(full.working[0]() is None)}
        )
    assert (emptied, full.active, full.free()) == ([True], False, [0, 1])
    full.full = False
    assert pages_text(ocr_of(FakeModel(), full), [marked(30)], {"cpu": lambda: emptied.append(False)}) == ["word32"]
    assert emptied == [True]


def test_the_model_loads_at_its_pinned_revision_onto_its_device_in_its_precision_from_the_cache_first() -> None:
    model, asked = FakeModel(), list[tuple[str, object, str, bool]]()
    made, built = counted(), list[tuple[Generating, Processing, Device]]()

    def load_model(repository: str, /, *, dtype: torch.dtype, revision: str, local_files_only: bool) -> object:
        asked.append((repository, dtype, revision, local_files_only))
        if local_files_only:
            raise OSError("not in the cache")
        return model

    def load_processor(repository: str, /, *, revision: str, local_files_only: bool) -> object:
        asked.append((repository, None, revision, local_files_only))
        return FakeProcessor()

    def reading(placed: Generating, processor: Processing, device: Device, /) -> OcrReading:
        built.append((placed, processor, device))
        return made

    found = loaded_ocr(GPU, OCR_MODEL, load_model, load_processor, reading)
    pinned = PINNED[OCR_MODEL]
    assert asked == [
        (OCR_MODEL, torch.bfloat16, pinned, True),
        (OCR_MODEL, torch.bfloat16, pinned, False),
        (OCR_MODEL, None, pinned, True),
    ]
    assert (found.model, model.device, found.device, found.reading) == (model, "cuda", GPU, made)
    assert built == [(model, found.processor, GPU)]


def test_a_model_that_cannot_be_loaded_says_what_to_check() -> None:
    def failing(repository: str, /, *, dtype: torch.dtype, revision: str, local_files_only: bool) -> object:
        raise OSError(f"401 Client Error: {repository}@{revision} in {dtype}, cached only: {local_files_only}")

    with pytest.raises(ModelUnavailableError, match=f"the model {OCR_MODEL} could not be loaded"):
        loaded_ocr(GPU, OCR_MODEL, failing)


def test_a_model_from_a_folder_that_holds_none_cannot_be_loaded(tmp_path: Path) -> None:
    with pytest.raises(ModelUnavailableError, match="could not be loaded"):
        loaded_ocr(CPU, str(tmp_path / "missing"))

    def model_alone(repository: str, /, *, dtype: torch.dtype, revision: str, local_files_only: bool) -> object:
        assert (repository, dtype, revision, local_files_only) == (str(tmp_path / "missing"), CPU.dtype, "main", True)
        return FakeModel()

    with pytest.raises(ModelUnavailableError, match="could not be loaded"):
        loaded_ocr(CPU, str(tmp_path / "missing"), model_alone)


def test_ocr_runs_on_the_device_the_other_models_would_and_loads_when_first_needed() -> None:
    assert ocr_device(None).name in {"cpu", "cuda", "mps"}
    assert ocr_device("-1").name == "cpu"
    module = ocr_module()
    assert (module.ocr_device, module.loaded_ocr, module.pages_text) == (ocr_device, loaded_ocr, pages_text)


def test_a_page_read_again_is_told_to_stop_on_the_device_it_is_read_on() -> None:
    ids = cast("torch.LongTensor", torch.tensor([[1, 2, 3, 4]], device="meta"))
    assert stops(FakeProcessor(), 3)(ids, None).device == ids.device


def test_letting_ocr_go_empties_the_cache_of_its_device() -> None:
    emptied: list[str] = []
    let_go(Device("cuda", torch.bfloat16), {"cuda": lambda: emptied.append("cuda")})
    let_go(CPU, {"cuda": lambda: emptied.append("cuda")})
    assert emptied == ["cuda"]


@dataclass(frozen=True, slots=True)
class _Generation:
    eos_token_id: int | list[int] | None


@dataclass(frozen=True, slots=True)
class _Configured:
    generation_config: _Generation


@dataclass(frozen=True, slots=True)
class _Special:
    all_special_ids: list[int]


@dataclass(frozen=True, slots=True)
class _Tokenized:
    tokenizer: _Special


@pytest.mark.parametrize("said, ends", [(7, {7}), ([7, 9], {7, 9}), (None, set[int]())])
def test_a_page_ends_at_any_token_the_model_ends_on_and_keeps_none_of_its_special_tokens(
    said: int | list[int] | None, ends: set[int]
) -> None:
    found = ends_of(_Configured(_Generation(said)), _Tokenized(_Special([3, 4])))
    assert (found.tokens, found.special, found.most_new, found.check) == (ends, {3, 4}, NEW_TOKENS, CHECK)


def test_ocr_loaded_on_the_cpu_reads_two_pages_at_a_time_and_still_generates_as_the_model_would(
    tmp_path: Path,
) -> None:
    tiny = tiny_ocr(tmp_path)
    ocr = loaded_ocr(CPU, str(tiny))
    assert ocr.reading.free() == list(range(CPU_SLOTS))
    ocr.reading.start(0, 0, PAGES[0])
    assert (ocr.reading.advance(), ocr.reading.active) == ([], True)
    ocr.reading.clear()
    inputs = prompted(ocr.processor, PAGES[0])
    made = ocr.model.generate(**inputs, max_new_tokens=STEPS, do_sample=False)
    assert [int(each) for each in made[0, inputs["input_ids"].shape[1] :]] == recomputed(tiny, PAGES[0], STEPS)
