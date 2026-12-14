import gc
from collections.abc import Callable
from dataclasses import dataclass

import torch
from PIL import Image

from sift.api.errors import ModelUnavailableError
from sift.domain.text.scans import LONGEST
from sift.inference.accelerator import GIB, Device
from sift.inference.ocr_engine import EAGER, Engine, OcrParts, Runner, Stops, prompted
from sift.inference.ocr_slots import Kernel, Slots, SlotShape

MOST_SLOTS = 8
SHARE = 2
CPU_SLOTS = 2
MARGIN = GIB // 2
MPS_RESERVE = 4 * GIB
TOO_LITTLE = "too little of the {}'s memory is free now to read scans: {:.1f} GiB"
TOO_LITTLE_REMEDY = "the next index tries again; free memory on it meanwhile"


@dataclass(frozen=True, slots=True)
class GpuMemory:
    free: Callable[[], tuple[int, int]]
    reserved: Callable[[], int]
    peak_reset: Callable[[], None]
    allocated: Callable[[], int]
    peak: Callable[[], int]
    emptied: Callable[[], None]


GPU_MEMORY = GpuMemory(
    torch.cuda.mem_get_info,
    torch.cuda.memory_reserved,
    torch.cuda.reset_peak_memory_stats,
    torch.cuda.memory_allocated,
    torch.cuda.max_memory_allocated,
    torch.cuda.empty_cache,
)


@dataclass(frozen=True, slots=True)
class MpsMemory:
    budget: Callable[[], int]
    allocated: Callable[[], int]


MPS_MEMORY = MpsMemory(torch.mps.recommended_max_memory, torch.mps.driver_allocated_memory)


@dataclass(frozen=True, slots=True)
class SlotLayout:
    parts: OcrParts
    stops: Stops
    longest_prompt: int
    kernel: Kernel | None

    def shape(self, count: int) -> SlotShape:
        text = self.parts.net.config.text_config
        length = self.longest_prompt + self.stops.most_new + self.stops.check
        return SlotShape(text.num_hidden_layers, count, length, text.num_key_value_heads, text.head_dim)

    @property
    def bytes_per_slot(self) -> int:
        return self.shape(1).bytes_per_slot(self.parts.dtype)

    def engine(self, count: int, runner: Runner) -> Engine:
        parts = self.parts
        return Engine(parts, Slots(self.shape(count), parts.device, parts.dtype, self.kernel), self.stops, runner)


def longest_prompt(parts: OcrParts) -> int:
    blank = Image.new("RGB", (LONGEST, LONGEST), "white")
    return prompted(parts.prompting, blank)["input_ids"].shape[1]


def _workspace(layout: SlotLayout, memory: GpuMemory) -> int:
    probe = layout.engine(1, EAGER)
    memory.peak_reset()
    before = memory.allocated()
    probe.start(0, 0, Image.new("RGB", (LONGEST, LONGEST), "white"))
    used = memory.peak() - before
    del probe
    _ = gc.collect()
    return used + MARGIN


def _gpu_room(layout: SlotLayout, device: Device, memory: GpuMemory) -> int:
    workspace = _workspace(layout, memory)
    memory.emptied()
    free, _ = memory.free()
    allowed = free if device.room is None else min(free, device.room - memory.reserved())
    return allowed - workspace


def _mps_room(memory: MpsMemory) -> int:
    return memory.budget() - memory.allocated() - MPS_RESERVE


def _counted(layout: SlotLayout, device: Device, room: int) -> int:
    count = min(MOST_SLOTS, room // SHARE // layout.bytes_per_slot)
    if count < 1:
        raise ModelUnavailableError(TOO_LITTLE.format(device.name, max(room, 0) / GIB), TOO_LITTLE_REMEDY)
    return count


def slots_for(layout: SlotLayout, device: Device, gpu: GpuMemory = GPU_MEMORY, mps: MpsMemory = MPS_MEMORY) -> int:
    if device.name == "cuda":
        return _counted(layout, device, _gpu_room(layout, device, gpu))
    if device.name == "mps":
        return _counted(layout, device, _mps_room(mps))
    return CPU_SLOTS
