from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from typing import cast

import torch
from PIL import Image

from sift.inference.ocr_engine import OcrParts, Stops
from sift.inference.ocr_plan import SlotLayout, longest_prompt
from sift.inference.ocr_slots import ATTENTION, Slots

VOCABULARY = 128
STOP, SPECIAL = 1, 3
PROMPT_PER = 100


@dataclass(frozen=True, slots=True)
class _TextConfig:
    num_hidden_layers: int = 1
    num_key_value_heads: int = 1
    head_dim: int = 2


@dataclass(frozen=True, slots=True)
class _Config:
    image_token_id: int = -1
    text_config: _TextConfig = field(default_factory=_TextConfig)


@dataclass(frozen=True, slots=True)
class _Hidden:
    last_hidden_state: torch.Tensor


@dataclass(frozen=True, slots=True)
class _Features:
    pooler_output: Sequence[torch.Tensor]


@dataclass(frozen=True, slots=True)
class _Language:
    def __call__(
        self,
        *,
        inputs_embeds: torch.Tensor,
        attention_mask: dict[str, None],
        position_ids: torch.Tensor,
        use_cache: bool,
        slots: Slots,
    ) -> _Hidden:
        assert (attention_mask, use_cache, isinstance(slots, Slots)) == ({"full_attention": None}, False, True)
        assert position_ids.shape[-1] == inputs_embeds.shape[1]
        return _Hidden(inputs_embeds)

    def set_attn_implementation(self, name: str, /) -> None:
        assert name == ATTENTION


@dataclass(frozen=True, slots=True)
class _Inner:
    language_model: _Language = field(default_factory=_Language)


@dataclass(frozen=True, slots=True)
class ScriptedNet:
    following: Mapping[int, int]
    config: _Config = field(default_factory=_Config)
    model: _Inner = field(default_factory=_Inner)

    def lm_head(self, hidden: torch.Tensor, /) -> torch.Tensor:
        now = hidden[:, 0].round().long()
        after = torch.tensor([self.following.get(int(each), STOP) for each in now])
        return torch.nn.functional.one_hot(after, VOCABULARY).float()

    def get_image_features(
        self, *, pixel_values: torch.Tensor, image_sizes: torch.Tensor, return_dict: bool
    ) -> _Features:
        assert return_dict is True
        assert len(image_sizes) == 1
        return _Features([torch.zeros(0, 2, dtype=pixel_values.dtype)])

    def get_input_embeddings(self) -> "_WordVectors":
        return _WordVectors()


@dataclass(frozen=True, slots=True)
class _WordVectors:
    def __call__(self, ids: torch.Tensor, /) -> torch.Tensor:
        return ids.float().unsqueeze(-1).expand(*ids.shape, 2)


@dataclass(frozen=True, slots=True)
class FirstWord:
    def apply_chat_template(
        self, conversation: Sequence[Mapping[str, object]], **options: object
    ) -> dict[str, torch.Tensor]:
        assert options == {"add_generation_prompt": True, "tokenize": True, "return_dict": True, "return_tensors": "pt"}
        ((part,),) = [cast("list[dict[str, object]]", message["content"]) for message in conversation]
        image = part["image"]
        assert isinstance(image, Image.Image)
        return {
            "input_ids": torch.tensor([[image.width] * max(1, image.height // PROMPT_PER)]),
            "pixel_values": torch.zeros(1, 1),
            "image_sizes": torch.tensor([[image.height, image.width]]),
        }


def page(first: int) -> Image.Image:
    return Image.new("RGB", (first, 40), "white")


def scripted(following: Mapping[int, int], most_new: int, check: int = 8) -> SlotLayout:
    parts = OcrParts(ScriptedNet(following), FirstWord(), "cpu", torch.float32)
    return SlotLayout(
        parts, Stops(frozenset({STOP}), frozenset({SPECIAL}), most_new, check), longest_prompt(parts), None
    )
