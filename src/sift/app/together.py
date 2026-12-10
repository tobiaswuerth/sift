from collections.abc import Callable, Sequence
from concurrent.futures import ThreadPoolExecutor


def each_at_once[T, R](run: Callable[[T], R], items: Sequence[T]) -> list[R]:
    if len(items) <= 1:
        return [run(one) for one in items]
    with ThreadPoolExecutor(len(items), thread_name_prefix="sift-machines") as pool:
        return list(pool.map(run, items))
