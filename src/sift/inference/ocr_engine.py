from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from typing import Protocol, final

import torch
from PIL import Image

from sift.domain.text.scans import tokens_looping, without_token_loop
from sift.inference.ocr_slots import Slots, registered

type DecodeStep = Callable[[], torch.Tensor]
type DecodeSteps = Callable[[], None]


class Features(Protocol):
    @property
    def pooler_output(self) -> Sequence[torch.Tensor]: ...


class TextConfig(Protocol):
    @property
    def num_hidden_layers(self) -> int: ...

    @property
    def num_key_value_heads(self) -> int: ...

    @property
    def head_dim(self) -> int: ...


class NetConfig(Protocol):
    @property
    def image_token_id(self) -> int: ...

    @property
    def text_config(self) -> TextConfig: ...


class WordVectors(Protocol):
    def __call__(self, ids: torch.Tensor, /) -> torch.Tensor: ...


class Hidden(Protocol):
    @property
    def last_hidden_state(self) -> torch.Tensor: ...


class Language(Protocol):
    def __call__(
        self,
        *,
        inputs_embeds: torch.Tensor,
        attention_mask: dict[str, None],
        position_ids: torch.Tensor,
        use_cache: bool,
        slots: Slots,
    ) -> Hidden: ...

    def set_attn_implementation(self, name: str, /) -> None: ...


class Inner(Protocol):
    @property
    def language_model(self) -> Language: ...


class Projection(Protocol):
    def __call__(self, hidden: torch.Tensor, /) -> torch.Tensor: ...


class Net(Protocol):
    @property
    def config(self) -> NetConfig: ...

    @property
    def model(self) -> Inner: ...

    @property
    def lm_head(self) -> Projection: ...

    def get_image_features(
        self, *, pixel_values: torch.Tensor, image_sizes: torch.Tensor, return_dict: bool
    ) -> Features: ...

    def get_input_embeddings(self) -> WordVectors: ...


class Prompting(Protocol):
    def apply_chat_template(
        self, conversation: Sequence[Mapping[str, object]], **options: object
    ) -> Mapping[str, torch.Tensor]: ...


@dataclass(frozen=True, slots=True)
class OcrParts:
    net: Net
    prompting: Prompting
    device: str
    dtype: torch.dtype


@dataclass(frozen=True, slots=True)
class Stops:
    tokens: frozenset[int]
    special: frozenset[int]
    most_new: int
    check: int


@dataclass(frozen=True, slots=True)
class PageRead:
    key: int
    tokens: tuple[int, ...]
    looped: bool


@dataclass(frozen=True, slots=True)
class Runner:
    step: Callable[[DecodeStep], DecodeStep]
    steps: Callable[[DecodeSteps], DecodeSteps]


def as_is[F: Callable[[], object]](run: F) -> F:
    return run


EAGER = Runner(as_is, as_is)


def prompted(prompting: Prompting, image: Image.Image) -> Mapping[str, torch.Tensor]:
    asked = [{"role": "user", "content": [{"type": "image", "image": image}]}]
    return prompting.apply_chat_template(
        asked, add_generation_prompt=True, tokenize=True, return_dict=True, return_tensors="pt"
    )


def _embedded(parts: OcrParts, inputs: Mapping[str, torch.Tensor]) -> torch.Tensor:
    net = parts.net
    ids = inputs["input_ids"].to(parts.device)
    features = net.get_image_features(
        pixel_values=inputs["pixel_values"].to(parts.device, parts.dtype),
        image_sizes=inputs["image_sizes"],
        return_dict=True,
    ).pooler_output[0]
    words = net.get_input_embeddings()(ids)
    return words.masked_scatter((ids == net.config.image_token_id).unsqueeze(-1), features.to(words.dtype))


def _chosen(parts: OcrParts, slots: Slots, embeds: torch.Tensor, positions: torch.Tensor) -> torch.Tensor:
    made = parts.net.model.language_model(
        inputs_embeds=embeds,
        attention_mask={"full_attention": None},
        position_ids=positions,
        use_cache=False,
        slots=slots,
    )
    return parts.net.lm_head(made.last_hidden_state[:, -1]).argmax(-1)


def _read(key: int, made: Sequence[int], stops: Stops) -> PageRead:
    end = next((at for at, token in enumerate(made) if token in stops.tokens), len(made))
    looped = tokens_looping(made[:end])
    kept = [token for token in without_token_loop(made[:end]) if token not in stops.special]
    return PageRead(key, tuple(kept), looped)


def _complete(made: Sequence[int], stops: Stops) -> bool:
    return len(made) >= stops.most_new or not stops.tokens.isdisjoint(made) or tokens_looping(made)


@final
class Engine:
    __slots__ = ("_advance", "_history", "_keys", "_made", "_parts", "_slots", "_stops", "_tokens")

    def __init__(self, parts: OcrParts, slots: Slots, stops: Stops, runner: Runner) -> None:
        self._parts, self._slots, self._stops = parts, slots, stops
        parts.net.model.language_model.set_attn_implementation(registered())
        count = slots.shape.count
        self._tokens = torch.zeros((count, 1), dtype=torch.long, device=parts.device)
        self._history = torch.zeros((count, stops.check), dtype=torch.long, device=parts.device)
        self._keys: list[int | None] = [None] * count
        self._made: list[list[int]] = [[] for _ in range(count)]
        self._advance: DecodeSteps = self._captured(runner)

    @property
    def count(self) -> int:
        return self._slots.shape.count

    @property
    def active(self) -> bool:
        return any(key is not None for key in self._keys)

    def free(self) -> list[int]:
        return [slot for slot, key in enumerate(self._keys) if key is None]

    def _next(self) -> torch.Tensor:
        words = self._parts.net.get_input_embeddings()(self._tokens)
        found = _chosen(self._parts, self._slots, words, self._slots.where[:, None])
        self._tokens[:, 0] = found
        _ = self._slots.where.add_(1)
        return found

    def _captured(self, runner: Runner) -> DecodeSteps:
        step = runner.step(self._next)

        def steps() -> None:
            for column in range(self._stops.check):
                self._history[:, column] = step()

        with torch.inference_mode():
            return runner.steps(steps)

    def start(self, slot: int, key: int, image: Image.Image) -> None:
        parts = self._parts
        inputs = prompted(parts.prompting, image)
        with torch.inference_mode():
            embeds = _embedded(parts, inputs)
            size = embeds.shape[1]
            self._slots.filling = slot
            try:
                first = _chosen(parts, self._slots, embeds, torch.arange(size, device=parts.device)[None])
            finally:
                self._slots.filling = None
            self._tokens[slot, 0] = first[0]
            self._slots.where[slot] = size
        self._keys[slot], self._made[slot] = key, [int(first[0])]

    def advance(self) -> list[PageRead]:
        with torch.inference_mode():
            self._advance()
            rows = [[int(token) for token in row] for row in self._history.cpu()]
        done: list[PageRead] = []
        for slot, key in enumerate(self._keys):
            if key is None:
                continue
            made = self._made[slot]
            made.extend(rows[slot])
            if _complete(made, self._stops):
                done.append(_read(key, made, self._stops))
                self._keys[slot] = None
        self._slots.rest(self.free())
        return done

    def clear(self) -> None:
        self._keys = [None] * self.count
        self._slots.rest(self.free())
