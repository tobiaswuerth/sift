from collections import deque
from collections.abc import Iterable, Iterator, Sequence
from dataclasses import dataclass, field
from itertools import islice
from pathlib import Path
from typing import Protocol

MOST_LOOKED_AHEAD = 1_000


class FileTask(Protocol):
    @property
    def path(self) -> Path: ...

    @property
    def size(self) -> int: ...


@dataclass(frozen=True, slots=True)
class BeingRead:
    size: int
    passing: bool


def _fits(reading: Sequence[BeingRead], size: int, most: int) -> bool:
    return not reading or sum(each.size for each in reading) + size <= most


def _passing[A: FileTask](waiting: Iterable[tuple[int, A]], room: int) -> int | None:
    return next((place for place, (_, asked) in enumerate(waiting, 1) if asked.size <= room), None)


@dataclass(slots=True)
class Feed[A: FileTask]:
    coming: Iterator[tuple[int, A]]
    waiting: deque[tuple[int, A]] = field(default_factory=deque[tuple[int, A]])
    again: set[int] = field(default_factory=set[int])

    def ahead(self, count: int) -> int:
        self.waiting.extend(islice(self.coming, max(0, count - len(self.waiting))))
        return min(count, len(self.waiting))

    def given(self, reading: Sequence[BeingRead], most: int) -> tuple[int, A, bool] | None:
        if not self.ahead(1):
            return None
        if _fits(reading, self.waiting[0][1].size, most):
            return *self.waiting.popleft(), False
        if all(each.passing for each in reading):
            return None
        room = most - sum(each.size for each in reading)
        if (place := _passing(islice(self.waiting, 1, self.ahead(MOST_LOOKED_AHEAD)), room)) is None:
            return None
        at, asked = self.waiting[place]
        del self.waiting[place]
        return at, asked, True

    def back(self, at: int, asked: A) -> bool:
        if at in self.again:
            return False
        self.again.add(at)
        self.waiting.appendleft((at, asked))
        return True
