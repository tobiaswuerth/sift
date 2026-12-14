import tracemalloc
from collections.abc import Callable


def steady_peak[T](work: Callable[[], T]) -> tuple[T, int]:
    work()
    tracemalloc.start()
    try:
        return work(), tracemalloc.get_traced_memory()[1]
    finally:
        tracemalloc.stop()
