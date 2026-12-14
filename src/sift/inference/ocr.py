import io
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from types import MappingProxyType
from typing import Protocol, cast, final, override

import torch
from PIL import Image
from transformers import LightOnOcrForConditionalGeneration, LightOnOcrProcessor, StoppingCriteria, StoppingCriteriaList
from transformers.utils import logging as transformers_logging

from sift.api.errors import ModelUnavailableError
from sift.domain.text.scans import looping, without_loop, worth_reading
from sift.inference.accelerator import CACHES, MACHINE, Device, Machine, emptied
from sift.inference.hub import OCR_MODEL, hub
from sift.inference.local import this_device
from sift.inference.ocr_cuda import FLASH, GRAPHED
from sift.inference.ocr_engine import EAGER, Net, OcrParts, PageRead, Prompting, Runner, Stops, prompted
from sift.inference.ocr_plan import SlotLayout, longest_prompt, slots_for
from sift.inference.ocr_slots import Kernel
from sift.inference.unavailable import cache_first, loading, within_memory

NEW_TOKENS = 4096
CHECK = 16
LOOP_STEP = 16
RETRY_PENALTY = 1.1
COLOURS = "RGB"
GREY = "L"
DEFAULT_REVISION = "main"
KERNELS: Mapping[str, Kernel] = MappingProxyType({"cuda": FLASH})
RUNNERS: Mapping[str, Runner] = MappingProxyType({"cuda": GRAPHED})


class Generating(Protocol):
    def to(self, device: str, /) -> "Generating": ...

    def eval(self) -> "Generating": ...

    def generate(self, **inputs: object) -> torch.Tensor: ...


class Processing(Prompting, Protocol):
    def decode(self, ids: torch.Tensor | Sequence[int], /, *, skip_special_tokens: bool) -> str: ...


class OcrReading(Protocol):
    @property
    def active(self) -> bool: ...

    def free(self) -> list[int]: ...

    def start(self, slot: int, key: int, image: Image.Image) -> None: ...

    def advance(self) -> list[PageRead]: ...

    def clear(self) -> None: ...


class OcrNet(Net, Generating, Protocol):
    @property
    def generation_config(self) -> "_Generation": ...

    @override
    def to(self, device: str, /) -> "OcrNet": ...

    @override
    def eval(self) -> "OcrNet": ...


class OcrProcessor(Processing, Protocol):
    @property
    def tokenizer(self) -> "_Special": ...


class MakeOcrReading(Protocol):
    def __call__(self, model: OcrNet, processor: OcrProcessor, device: Device, /) -> OcrReading: ...


class LoadModel(Protocol):
    def __call__(self, repository: str, /, *, dtype: torch.dtype, revision: str, local_files_only: bool) -> object: ...


class LoadProcessor(Protocol):
    def __call__(self, repository: str, /, *, revision: str, local_files_only: bool) -> object: ...


class _PretrainedProcessor(Protocol):
    def __call__(
        self, repository: str, /, *, revision: str, fix_mistral_regex: bool, local_files_only: bool
    ) -> object: ...


class _Configured(Protocol):
    @property
    def generation_config(self) -> "_Generation": ...


class _Generation(Protocol):
    @property
    def eos_token_id(self) -> int | list[int] | None: ...


class _Tokenized(Protocol):
    @property
    def tokenizer(self) -> "_Special": ...


class _Special(Protocol):
    @property
    def all_special_ids(self) -> list[int]: ...


@dataclass(frozen=True, slots=True)
class Ocr:
    model: Generating
    processor: Processing
    device: Device
    reading: OcrReading


@final
class _Looped(StoppingCriteria):
    def __init__(self, processor: Processing, prompt: int) -> None:
        self.processor, self.prompt = processor, prompt

    def _looped(self, input_ids: torch.LongTensor) -> bool:
        new = input_ids.shape[1] - self.prompt
        return new % LOOP_STEP == 0 and looping(
            self.processor.decode(input_ids[0, self.prompt :], skip_special_tokens=True)
        )

    @override
    def __call__(
        self, input_ids: torch.LongTensor, scores: tuple[torch.Tensor] | None, **kwargs: object
    ) -> torch.BoolTensor:
        stop = self._looped(input_ids)
        found = torch.full((input_ids.shape[0],), stop, dtype=torch.bool, device=input_ids.device)
        return cast("torch.BoolTensor", found)


def stops(processor: Processing, prompt: int) -> StoppingCriteriaList:
    return StoppingCriteriaList([_Looped(processor, prompt)])


def _moved(inputs: Mapping[str, torch.Tensor], device: Device) -> dict[str, torch.Tensor]:
    return {
        key: value.to(device.name, device.dtype) if value.is_floating_point() else value.to(device.name)
        for key, value in inputs.items()
    }


def _penalised(ocr: Ocr, picture: Image.Image) -> str:
    inputs = _moved(prompted(ocr.processor, picture), ocr.device)
    prompt = inputs["input_ids"].shape[1]
    with torch.inference_mode():
        made = ocr.model.generate(
            **inputs,
            max_new_tokens=NEW_TOKENS,
            do_sample=False,
            stopping_criteria=stops(ocr.processor, prompt),
            repetition_penalty=RETRY_PENALTY,
        )
    return ocr.processor.decode(made[0, prompt:], skip_special_tokens=True)


def _worth_reading(picture: Image.Image) -> bool:
    darkest, lightest = cast("tuple[int, int]", picture.convert(GREY).getextrema())
    return worth_reading(picture.width, picture.height, darkest, lightest)


def _opened(picture: bytes) -> Image.Image:
    with Image.open(io.BytesIO(picture)) as opened:
        return opened.convert(COLOURS)


def _read_all(reading: OcrReading, pictures: Sequence[Image.Image]) -> dict[int, PageRead]:
    waiting, found = list(enumerate(pictures)), dict[int, PageRead]()
    try:
        while True:
            for slot in reading.free():
                if not waiting:
                    break
                reading.start(slot, *waiting.pop(0))
            if not reading.active:
                return found
            found.update((read.key, read) for read in reading.advance())
    finally:
        reading.clear()


def _text(ocr: Ocr, picture: Image.Image, read: PageRead) -> str:
    text = ocr.processor.decode(read.tokens, skip_special_tokens=True)
    if read.looped or looping(text):
        text = max(without_loop(text), without_loop(_penalised(ocr, picture)), key=len)
    return without_loop(text)


def _texts(ocr: Ocr, pictures: Sequence[bytes]) -> list[str]:
    opened = [_opened(picture) for picture in pictures]
    asked = [at for at, picture in enumerate(opened) if _worth_reading(picture)]
    reads = _read_all(ocr.reading, [opened[at] for at in asked])
    texts = [""] * len(pictures)
    for place, at in enumerate(asked):
        texts[at] = _text(ocr, opened[at], reads[place])
    return texts


def pages_text(
    ocr: Ocr, pictures: Sequence[bytes], caches: Mapping[str, Callable[[], None]] = CACHES, machine: Machine = MACHINE
) -> list[str]:
    machine.threads(ocr.device.threads)
    try:
        return within_memory(OCR_MODEL, ocr.device.name, lambda: _texts(ocr, pictures))
    except ModelUnavailableError as error:
        said = error.message, error.remedy
    emptied(ocr.device, caches)
    raise ModelUnavailableError(*said)


def let_go(device: Device, caches: Mapping[str, Callable[[], None]] = CACHES) -> None:
    emptied(device, caches)


def ends_of(model: _Configured, processor: _Tokenized) -> Stops:
    ends = model.generation_config.eos_token_id
    listed = [] if ends is None else [ends] if isinstance(ends, int) else ends
    special = processor.tokenizer.all_special_ids
    return Stops(frozenset(listed), frozenset(special), NEW_TOKENS, CHECK)


def engine_of(model: OcrNet, processor: OcrProcessor, device: Device) -> OcrReading:
    parts = OcrParts(model, processor, device.name, device.dtype)
    layout = SlotLayout(parts, ends_of(model, processor), longest_prompt(parts), KERNELS.get(device.name))
    count = within_memory(OCR_MODEL, device.name, lambda: slots_for(layout, device))
    return within_memory(OCR_MODEL, device.name, lambda: layout.engine(count, RUNNERS.get(device.name, EAGER)))


def _pretrained_model(repository: str, /, *, dtype: torch.dtype, revision: str, local_files_only: bool) -> object:
    load = cast("LoadModel", LightOnOcrForConditionalGeneration.from_pretrained)
    return load(repository, dtype=dtype, revision=revision, local_files_only=local_files_only)


def _pretrained_processor(repository: str, /, *, revision: str, local_files_only: bool) -> object:
    load = cast("_PretrainedProcessor", LightOnOcrProcessor.from_pretrained)
    return load(repository, revision=revision, fix_mistral_regex=True, local_files_only=local_files_only)


def loaded_ocr(
    device: Device,
    name: str = OCR_MODEL,
    load_model: LoadModel = _pretrained_model,
    load_processor: LoadProcessor = _pretrained_processor,
    reading: MakeOcrReading = engine_of,
) -> Ocr:
    repository, pinned_at = hub(name)
    revision = pinned_at or DEFAULT_REVISION

    def model(*, local_files_only: bool) -> OcrNet:
        loaded = load_model(repository, dtype=device.dtype, revision=revision, local_files_only=local_files_only)
        return cast("OcrNet", loaded)

    def processor(*, local_files_only: bool) -> OcrProcessor:
        return cast("OcrProcessor", load_processor(repository, revision=revision, local_files_only=local_files_only))

    def load() -> Ocr:
        transformers_logging.set_verbosity_error()
        placed, made = cache_first(model).to(device.name).eval(), cache_first(processor)
        return Ocr(placed, made, device, reading(placed, made, device))

    return loading(name, device, load)


def ocr_device(gpus: str | None) -> Device:
    return this_device(gpus)
