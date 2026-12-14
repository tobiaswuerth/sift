import contextlib
import sqlite3
from collections.abc import Callable, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import cast

import torch

from sift.api.errors import ModelUnavailableError
from sift.inference.accelerator import Device
from sift.inference.hub import OCR_MODEL
from sift.inference.loading import PageFailedError
from sift.inference.ocr import Generating, Ocr, OcrReading, Processing

GPU = Device("cuda", torch.bfloat16)
GIB_FULL = "the model ran out of memory on the cuda: CUDA out of memory"
UNLOADED = f"the model {OCR_MODEL} could not be loaded: 401"


@dataclass(slots=True)
class FakeOcr:
    device: Device = GPU
    full: bool = False
    unloadable: bool = False
    words: Callable[[int], str] = lambda at: f"read page {at + 1}"
    read: list[int] = field(default_factory=list[int])
    seen: list[bytes] = field(default_factory=list[bytes])
    loads: int = 0
    devices: int = 0
    interrupted_at: int | None = None
    then: Device | None = None
    stores: list[Path] = field(default_factory=list[Path])
    hidden: list[str | None] = field(default_factory=list[str | None])
    let_go_of: list[Device] = field(default_factory=list[Device])

    def let_go(self, device: Device) -> None:
        self.let_go_of.append(device)

    def ocr_device(self, gpus: str | None) -> Device:
        self.devices += 1
        self.hidden.append(gpus)
        if self.devices > 1 and self.then is not None:
            self.device = self.then
        return self.device

    def loaded_ocr(self, device: Device) -> Ocr:
        self.loads += 1
        if self.unloadable:
            raise ModelUnavailableError(UNLOADED, "log in")
        return Ocr(cast("Generating", object()), cast("Processing", object()), device, cast("OcrReading", object()))

    def pages_text(self, ocr: Ocr, pictures: Sequence[bytes]) -> list[str]:
        assert ocr.device == self.device
        if len(self.read) == self.interrupted_at:
            raise KeyboardInterrupt
        self.read.append(len(pictures))
        self.seen.extend(pictures)
        for store in self.stores:
            with contextlib.closing(sqlite3.connect(store, timeout=0)) as other:
                _ = other.execute("BEGIN IMMEDIATE")
                other.rollback()
        if self.full:
            raise ModelUnavailableError(GIB_FULL, "free the GPU's memory")
        return [self.words(at) for at in range(len(pictures))]


WORKER_OCR = "workers/ocr-model"


@dataclass(slots=True)
class FakeReader:
    named: str = WORKER_OCR
    unreachable: str | None = None
    failing: str | None = None
    page_failing: str | None = None
    at_once: int = 32
    read: list[int] = field(default_factory=list[int])
    asked: int = 0
    closed: int = 0

    @property
    def model(self) -> str:
        if self.unreachable is not None:
            raise ModelUnavailableError(self.unreachable, "start the worker")
        return self.named

    @property
    def pages_at_once(self) -> int:
        return self.at_once

    def pages_text(self, pictures: Sequence[bytes]) -> list[str]:
        self.asked += 1
        if self.failing is not None:
            raise ModelUnavailableError(self.failing, "see the worker's log")
        if self.page_failing is not None and self.asked == 1:
            raise PageFailedError(self.page_failing, "see the worker's log")
        self.read.append(len(pictures))
        return [f"read page {at + 1}" for at in range(len(pictures))]

    def close(self) -> None:
        self.closed += 1
