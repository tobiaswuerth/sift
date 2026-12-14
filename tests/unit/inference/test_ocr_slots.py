from dataclasses import dataclass

import pytest
import torch

from sift.inference.ocr_cuda import Flash
from sift.inference.ocr_slots import Kernel, Slots, SlotShape, attention
from tests.varlen import reference

HEADS, PAIRS, DIM, LENGTH, PROMPT = 4, 2, 8, 12, 5
SCALE = 0.3
WHERE = (3, 7)


@dataclass(frozen=True, slots=True)
class Layer:
    layer_idx: int = 1


def by_hand(query: torch.Tensor, keys: torch.Tensor, values: torch.Tensor) -> torch.Tensor:
    keys = keys.transpose(0, 1).repeat_interleave(HEADS // PAIRS, 0)
    values = values.transpose(0, 1).repeat_interleave(HEADS // PAIRS, 0)
    weights = (query @ keys.transpose(1, 2) * SCALE).softmax(-1)
    return (weights @ values).transpose(0, 1)


def made(kernel: Kernel | None, seed: int) -> tuple[Slots, torch.Generator]:
    drawn = torch.Generator().manual_seed(seed)
    slots = Slots(SlotShape(2, len(WHERE), LENGTH, PAIRS, DIM), "cpu", torch.float32, kernel)
    for held in [*slots.keys, *slots.values]:
        _ = held.copy_(torch.randn(held.shape, generator=drawn))
    return slots, drawn


@pytest.mark.parametrize("kernel", [None, Flash(reference)], ids=["attention", "flash"])
def test_a_step_attends_each_slot_to_its_own_keys_up_to_the_new_one_it_keeps(kernel: Kernel | None) -> None:
    slots, drawn = made(kernel, 3)
    _ = slots.where.copy_(torch.tensor(WHERE))
    query = torch.randn(len(WHERE), HEADS, 1, DIM, generator=drawn)
    key, value = (torch.randn(len(WHERE), PAIRS, 1, DIM, generator=drawn) for _ in range(2))
    out, _ = attention(Layer(), query, key, value, None, slots=slots, scaling=SCALE)
    for slot, where in enumerate(WHERE):
        assert torch.equal(slots.keys[1][slot, where], key[slot, :, 0])
        assert torch.equal(slots.values[1][slot, where], value[slot, :, 0])
        kept = slots.keys[1][slot, : where + 1], slots.values[1][slot, : where + 1]
        torch.testing.assert_close(out[slot], by_hand(query[slot], *kept))


def test_a_page_s_prompt_is_kept_in_its_slot_alone_and_attended_causally() -> None:
    slots, drawn = made(None, 5)
    before = slots.keys[1][0].clone()
    slots.filling = 1
    query = torch.randn(1, HEADS, PROMPT, DIM, generator=drawn)
    key, value = (torch.randn(1, PAIRS, PROMPT, DIM, generator=drawn) for _ in range(2))
    out, _ = attention(Layer(), query, key, value, None, slots=slots, scaling=SCALE)
    keys, values = key[0].transpose(0, 1), value[0].transpose(0, 1)
    assert torch.equal(slots.keys[1][1, :PROMPT], keys)
    assert torch.equal(slots.values[1][1, :PROMPT], values)
    assert torch.equal(slots.keys[1][0], before)
    for at in range(PROMPT):
        torch.testing.assert_close(out[0, at], by_hand(query[0, :, at : at + 1], keys[: at + 1], values[: at + 1])[0])


def test_slots_left_idle_start_again_at_their_first_position() -> None:
    slots, _ = made(None, 7)
    _ = slots.where.copy_(torch.tensor(WHERE))
    slots.rest([])
    assert torch.equal(slots.where, torch.tensor(WHERE))
    slots.rest([1])
    assert torch.equal(slots.where, torch.tensor([WHERE[0], 0]))
