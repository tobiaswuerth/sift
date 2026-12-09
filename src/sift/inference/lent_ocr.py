import threading
import time
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import TYPE_CHECKING

from sift.api.errors import ModelUnavailableError
from sift.inference.loading import OcrModule, ocr_module

if TYPE_CHECKING:
    from sift.inference.ocr import Ocr

IDLE_SECONDS = 300.0
BUSY = "too little of the GPU's memory is free now to read scans"
BUSY_REMEDY = "the next index tries again; free the worker's GPU meanwhile"


@dataclass(slots=True, eq=False)
class LentOcr:
    gpus: str | None
    module: Callable[[], OcrModule] = ocr_module
    clock: Callable[[], float] = time.perf_counter
    lock: threading.Lock = field(default_factory=threading.Lock)
    held: "Ocr | None" = None
    used: float = 0.0

    def page_text(self, picture: bytes) -> str:
        with self.lock:
            try:
                (text,) = self.module().pages_text(self._loaded(), [picture])
            finally:
                self.used = self.clock()
            return text

    def release_idle(self) -> bool:
        if not self.lock.acquire(blocking=False):
            return False
        try:
            held = self.held
            if held is None or self.clock() - self.used < IDLE_SECONDS:
                return False
            device, self.held = held.device, None
            del held
            self.module().let_go(device)
            return True
        finally:
            self.lock.release()

    def _loaded(self) -> "Ocr":
        if self.held is None:
            module = self.module()
            device = module.ocr_device(self.gpus)
            if device.busy:
                raise ModelUnavailableError(BUSY, BUSY_REMEDY)
            self.held = module.loaded_ocr(device)
        return self.held


def lent_ocr(gpus: str | None) -> LentOcr:
    return LentOcr(gpus)
