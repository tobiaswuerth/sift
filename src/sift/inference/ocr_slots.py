from dataclasses import dataclass
from typing import TYPE_CHECKING, Protocol, cast, final

import torch
from torch.nn.functional import scaled_dot_product_attention
from transformers import AttentionInterface
from transformers.integrations import sdpa_attention

if TYPE_CHECKING:
    from collections.abc import Callable

ATTENTION = "sift-ocr"


class Layer(Protocol):
    @property
    def layer_idx(self) -> int: ...


@dataclass(frozen=True, slots=True)
class Spans:
    starts_q: torch.Tensor
    starts_k: torch.Tensor
    longest: int
    used: torch.Tensor
    scale: float | None


class Kernel(Protocol):
    def __call__(
        self, query: torch.Tensor, key: torch.Tensor, value: torch.Tensor, spans: Spans, /
    ) -> torch.Tensor: ...


@dataclass(frozen=True, slots=True)
class SlotShape:
    layers: int
    count: int
    length: int
    heads: int
    dim: int

    def bytes_per_slot(self, dtype: torch.dtype) -> int:
        return 2 * self.layers * self.length * self.heads * self.dim * dtype.itemsize


@final
class Slots:
    __slots__ = (
        "_kernel",
        "_positions",
        "_rows",
        "_starts_k",
        "_starts_q",
        "filling",
        "keys",
        "shape",
        "values",
        "where",
    )

    def __init__(self, shape: SlotShape, device: str, dtype: torch.dtype, kernel: Kernel | None) -> None:
        size = (shape.count, shape.length, shape.heads, shape.dim)
        self.shape, self._kernel = shape, kernel
        self.keys = [torch.zeros(size, dtype=dtype, device=device) for _ in range(shape.layers)]
        self.values = [torch.zeros(size, dtype=dtype, device=device) for _ in range(shape.layers)]
        self.where = torch.zeros(shape.count, dtype=torch.long, device=device)
        self._rows = torch.arange(shape.count, device=device)
        self._positions = torch.arange(shape.length, device=device)
        self._starts_q = torch.arange(shape.count + 1, dtype=torch.int32, device=device)
        self._starts_k = self._starts_q * shape.length
        self.filling: int | None = None

    def fill(self, slot: int, key: torch.Tensor, value: torch.Tensor, layer: int) -> None:
        size = key.shape[2]
        self.keys[layer][slot, :size] = key[0].transpose(0, 1)
        self.values[layer][slot, :size] = value[0].transpose(0, 1)

    def step(self, key: torch.Tensor, value: torch.Tensor, layer: int) -> tuple[torch.Tensor, torch.Tensor]:
        self.keys[layer][self._rows, self.where] = key[:, :, 0]
        self.values[layer][self._rows, self.where] = value[:, :, 0]
        return self.keys[layer], self.values[layer]

    def rest(self, idle: list[int]) -> None:
        if idle:
            self.where[torch.tensor(idle, device=self.where.device)] = 0

    def attend(self, query: torch.Tensor, key: torch.Tensor, value: torch.Tensor, scale: float | None) -> torch.Tensor:
        count, dim = self.shape.count, self.shape.dim
        if self._kernel is not None:
            heads = self.shape.heads
            spans = Spans(self._starts_q, self._starts_k, self.shape.length, (self.where + 1).to(torch.int32), scale)
            out = self._kernel(query[:, :, 0].contiguous(), key.view(-1, heads, dim), value.view(-1, heads, dim), spans)
            return out.view(count, 1, -1, dim)
        seen = (self._positions[None, :] <= self.where[:, None])[:, None, None, :]
        out = scaled_dot_product_attention(
            query, key.transpose(1, 2), value.transpose(1, 2), attn_mask=seen, scale=scale, enable_gqa=True
        )
        return out.transpose(1, 2)


def attention(
    module: Layer,
    query: torch.Tensor,
    key: torch.Tensor,
    value: torch.Tensor,
    mask: torch.Tensor | None,
    **kwargs: object,
) -> tuple[torch.Tensor, None]:
    slots, scaling = kwargs.get("slots"), cast("float | None", kwargs.get("scaling"))
    if not isinstance(slots, Slots):
        sdpa = cast("Callable[..., tuple[torch.Tensor, object]]", sdpa_attention.sdpa_attention_forward)
        out, _ = sdpa(module, query, key, value, mask, scaling=scaling)
        return out, None
    if slots.filling is not None:
        slots.fill(slots.filling, key, value, module.layer_idx)
        out = scaled_dot_product_attention(query, key, value, is_causal=True, scale=scaling, enable_gqa=True)
        return out.transpose(1, 2), None
    stored_key, stored_value = slots.step(key, value, module.layer_idx)
    return slots.attend(query, stored_key, stored_value, scaling), None


def registered() -> str:
    register = cast("Callable[[str, Callable[..., tuple[torch.Tensor, None]]], None]", AttentionInterface.register)
    register(ATTENTION, attention)
    return ATTENTION
