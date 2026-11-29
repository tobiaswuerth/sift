from collections.abc import Callable
from types import MappingProxyType
from typing import Protocol

from sift.api.errors import ModelUnavailableError
from sift.inference.accelerator import Device, host_full, too_large

BROKEN_REMEDY = "check the name in SIFT_EMBED_MODEL or SIFT_RERANK_MODEL; if it is right, report this with the name"
UNLOADED_REMEDY = (
    "check the network and the name in SIFT_EMBED_MODEL or SIFT_RERANK_MODEL; for a gated model, log in: hf auth login"
)
SMALLER_REMEDY = "free memory others hold, or name a smaller model in SIFT_EMBED_MODEL or SIFT_RERANK_MODEL"
FULL_REMEDIES = MappingProxyType(
    {"cuda": "free the GPU's memory others hold, or set CUDA_VISIBLE_DEVICES=-1 to run the models on the CPU"}
)


def first_line(error: BaseException) -> str:
    return str(error).strip().split("\n")[0] or type(error).__name__


def _full(error: BaseException, device: str) -> str:
    return SMALLER_REMEDY if host_full(error) else FULL_REMEDIES.get(device, SMALLER_REMEDY)


def unloaded(name: str, error: BaseException, device: str) -> ModelUnavailableError:
    if too_large(error):
        remedy = _full(error, device)
    else:
        remedy = UNLOADED_REMEDY if isinstance(error, OSError) else BROKEN_REMEDY
    return ModelUnavailableError(f"the model {name} could not be loaded: {first_line(error)}", remedy)


def within_memory[T](name: str, device: str, run: Callable[[], T]) -> T:
    try:
        return run()
    except RecursionError:
        raise
    except (RuntimeError, MemoryError, OSError) as error:
        if not too_large(error):
            raise
        said = f"the model {name} ran out of memory on the {device}: {first_line(error)}"
        raise ModelUnavailableError(said, _full(error, device)) from error


def loading[T](name: str, device: Device, load: Callable[[], T]) -> T:
    try:
        return load()
    except RecursionError:
        raise
    except (OSError, ValueError, RuntimeError, MemoryError) as error:
        raise unloaded(name, error, device.name) from error


class Loads[T](Protocol):
    def __call__(self, *, local_files_only: bool) -> T: ...


def cache_first[T](load: Loads[T]) -> T:
    try:
        return load(local_files_only=True)
    except OSError:
        return load(local_files_only=False)
