from pathlib import Path
from typing import TYPE_CHECKING, Protocol, cast

import torch
from PIL import Image
from tokenizers import Tokenizer
from tokenizers.models import WordLevel
from tokenizers.pre_tokenizers import WhitespaceSplit
from transformers import (
    LightOnOcrConfig,
    LightOnOcrForConditionalGeneration,
    LightOnOcrProcessor,
    PixtralImageProcessor,
    PreTrainedTokenizerFast,
)

from sift.inference.ocr_engine import Prompting, prompted
from tests.tiny_model import saved, seeded

if TYPE_CHECKING:
    from collections.abc import Callable

IMAGE, BREAK, END = "<|image_pad|>", "<|vision_pad|>", "<|vision_end|>"
START, STOP, PAD, UNKNOWN = "<|im_start|>", "<|im_end|>", "<|endoftext|>", "[UNK]"
WORDS = ("user", "assistant", "the", "river", "stone", "garden", "#", "$$")
NAMES = (PAD, STOP, START, IMAGE, BREAK, END, UNKNOWN, *WORDS)
PATCH, MERGE, SIDE, WIDTH = 14, 2, 56, 16
STRENGTH = 1.0
TEMPLATE = "".join(
    [
        "{% for message in messages %}",
        f"{START} {{{{ message.role }}}} ",
        "{% for part in message.content %}{% if part.type == 'image' %}",
        f"{IMAGE} ",
        "{% else %}{{ part.text }} {% endif %}{% endfor %}",
        f"{STOP} {{% endfor %}}",
        f"{{% if add_generation_prompt %}}{START} assistant {{% endif %}}",
    ]
)
PAGES = (Image.new("RGB", (60, 40), (200, 200, 200)), Image.new("RGB", (30, 70), (20, 20, 20)))


def _tokenizer() -> PreTrainedTokenizerFast:
    model = Tokenizer(WordLevel({name: at for at, name in enumerate(NAMES)}, unk_token=UNKNOWN))
    model.pre_tokenizer = WhitespaceSplit()
    return PreTrainedTokenizerFast(
        tokenizer_object=model,
        unk_token=UNKNOWN,
        pad_token=PAD,
        eos_token=STOP,
        additional_special_tokens=[START, IMAGE, BREAK, END],
        extra_special_tokens={"image_token": IMAGE, "image_break_token": BREAK, "image_end_token": END},
    )


def _config(tokenizer: PreTrainedTokenizerFast) -> LightOnOcrConfig:
    return LightOnOcrConfig(
        vision_config={
            "model_type": "pixtral",
            "hidden_size": WIDTH,
            "intermediate_size": WIDTH * 2,
            "num_hidden_layers": 1,
            "num_attention_heads": 2,
            "head_dim": WIDTH // 2,
            "image_size": SIDE,
            "patch_size": PATCH,
        },
        text_config={
            "model_type": "qwen3",
            "hidden_size": WIDTH,
            "intermediate_size": WIDTH * 2,
            "num_hidden_layers": 1,
            "num_attention_heads": 2,
            "num_key_value_heads": 1,
            "head_dim": WIDTH // 2,
            "vocab_size": len(tokenizer),
            "max_position_embeddings": 8192,
            "eos_token_id": tokenizer.eos_token_id,
            "pad_token_id": tokenizer.pad_token_id,
        },
        image_token_id=NAMES.index(IMAGE),
        spatial_merge_size=MERGE,
    )


def _strong() -> LightOnOcrForConditionalGeneration:
    net = LightOnOcrForConditionalGeneration(_config(_tokenizer()))
    with torch.no_grad():
        for weights in net.parameters():
            _ = weights.normal_(0, STRENGTH)
    return net


def tiny_ocr(folder: Path) -> Path:
    tokenizer = _tokenizer()
    pictures = PixtralImageProcessor(size={"longest_edge": SIDE}, patch_size=PATCH)
    processor = LightOnOcrProcessor(
        image_processor=pictures,
        tokenizer=tokenizer,
        patch_size=PATCH,
        spatial_merge_size=MERGE,
        chat_template=TEMPLATE,
    )
    saved(seeded(_strong)).save_pretrained(folder)
    saved(processor).save_pretrained(folder)
    return folder


class _Logits(Protocol):
    @property
    def logits(self) -> torch.Tensor: ...


class _Forward(Protocol):
    def __call__(
        self, *, input_ids: torch.Tensor, pixel_values: torch.Tensor, image_sizes: torch.Tensor
    ) -> _Logits: ...


def recomputed(folder: Path, image: Image.Image, steps: int) -> list[int]:
    net = cast("Callable[..., _Forward]", LightOnOcrForConditionalGeneration.from_pretrained)(
        folder, dtype=torch.float32
    )
    inputs = prompted(cast("Callable[..., Prompting]", LightOnOcrProcessor.from_pretrained)(folder), image)
    ids, made = inputs["input_ids"], list[int]()
    with torch.inference_mode():
        for _ in range(steps):
            found = net(input_ids=ids, pixel_values=inputs["pixel_values"], image_sizes=inputs["image_sizes"])
            made.append(int(found.logits[0, -1].argmax()))
            ids = torch.cat([ids, torch.tensor([[made[-1]]])], 1)
    return made
