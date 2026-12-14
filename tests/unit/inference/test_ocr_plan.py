from dataclasses import dataclass, field

import pytest
import torch

from sift.api.errors import ModelUnavailableError
from sift.domain.text.scans import LONGEST
from sift.inference.accelerator import CPU, GIB, Device
from sift.inference.ocr_plan import CPU_SLOTS, MARGIN, MOST_SLOTS, MPS_RESERVE, SHARE, GpuMemory, MpsMemory, slots_for
from sift.inference.ocr_slots import Slots
from tests.scripted_ocr import PROMPT_PER, scripted

LAYOUT = scripted({}, 400)
SLOT = LAYOUT.bytes_per_slot
PROBE = 3 * GIB


@dataclass(slots=True)
class FakeGpu:
    free_now: int
    reserved_now: int = 0
    allocated_now: int = 10 * GIB
    peak_now: int = 0
    emptied_times: int = 0
    resets: list[int] = field(default_factory=list[int])

    def memory(self) -> GpuMemory:
        return GpuMemory(self.free, self.reserved, self.peak_reset, self.allocated, self.peak, self.emptied)

    def free(self) -> tuple[int, int]:
        assert self.emptied_times == 1
        return self.free_now, 24 * GIB

    def reserved(self) -> int:
        return self.reserved_now

    def peak_reset(self) -> None:
        self.resets.append(self.allocated_now)
        self.peak_now = self.allocated_now + PROBE

    def allocated(self) -> int:
        return self.allocated_now

    def peak(self) -> int:
        return self.peak_now

    def emptied(self) -> None:
        self.emptied_times += 1


def gpu_slots(free: int, room: int | None = None, reserved: int = 0) -> int:
    fake = FakeGpu(free, reserved)
    found = slots_for(LAYOUT, Device("cuda", torch.bfloat16, room=room), fake.memory())
    assert fake.resets == [fake.allocated_now]
    return found


def test_ocr_on_a_gpu_takes_half_of_what_it_may_use_beside_a_page_s_workspace_and_at_most_eight_slots() -> None:
    workspace = PROBE + MARGIN
    assert gpu_slots(workspace + SHARE * 5 * SLOT) == 5
    assert gpu_slots(workspace + SHARE * 5 * SLOT + SHARE * SLOT - 1) == 5
    assert gpu_slots(100 * GIB) == MOST_SLOTS


def test_ocr_on_a_gpu_keeps_within_what_this_process_may_still_use() -> None:
    workspace = PROBE + MARGIN
    room = 4 * GIB + workspace + SHARE * 3 * SLOT
    assert gpu_slots(100 * GIB, room=room, reserved=4 * GIB) == 3


def test_a_gpu_too_full_for_one_slot_says_so_and_when_it_is_tried_again() -> None:
    with pytest.raises(
        ModelUnavailableError, match=r"too little of the cuda's memory is free now to read scans: 0\.0 GiB"
    ):
        gpu_slots(PROBE + MARGIN + SHARE * SLOT - 1)
    with pytest.raises(ModelUnavailableError, match=r"0\.0 GiB") as refused:
        gpu_slots(GIB)
    assert refused.value.remedy == "the next index tries again; free memory on it meanwhile"


def test_ocr_on_an_apple_gpu_takes_half_of_what_macos_allows_it_past_what_others_hold() -> None:
    def slots(budget: int, allocated: int) -> int:
        return slots_for(LAYOUT, Device("mps", torch.float32), mps=MpsMemory(lambda: budget, lambda: allocated))

    assert slots(MPS_RESERVE + 2 * GIB + SHARE * 2 * SLOT, 2 * GIB) == 2
    with pytest.raises(ModelUnavailableError, match="the mps's memory"):
        slots(MPS_RESERVE, 0)


def test_a_slot_takes_the_memory_planned_for_it() -> None:
    slots = Slots(LAYOUT.shape(3), "cpu", torch.float32, None)
    held = sum(each.nbytes for each in [*slots.keys, *slots.values])
    assert held == 3 * SLOT
    assert LAYOUT.shape(3).length == LONGEST // PROMPT_PER + 400 + 8


def test_ocr_on_the_cpu_reads_two_pages_at_a_time() -> None:
    assert slots_for(LAYOUT, CPU) == CPU_SLOTS
