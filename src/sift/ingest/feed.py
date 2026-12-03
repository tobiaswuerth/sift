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
    passed: int | None


def _fits(reading: Sequence[BeingRead], size: int, most: int) -> bool:
    return not reading or sum(each.size for each in reading) + size <= most


def _room(reading: Sequence[BeingRead], first: tuple[int, FileTask], most: int) -> int:
    passing = sum(each.size for each in reading if each.passed == first[0])
    return min(most - sum(each.size for each in reading), most - first[1].size - passing)


def _passing[A: FileTask](waiting: Iterable[tuple[int, A]], room: int) -> int | None:
    return next((place for place, (_, asked) in enumerate(waiting, 1) if asked.size <= room), None)


@dataclass(slots=True)
class Feed[A: FileTask]:
    coming: Iterator[tuple[int, A]]
    waiting: deque[tuple[int, A]] = field(default_factory=deque[tuple[int, A]])
    again: set[int] = field(default_factory=set[int])
    hung: set[int] = field(default_factory=set[int])

    def ahead(self, count: int) -> int:
        self.waiting.extend(islice(self.coming, max(0, count - len(self.waiting))))
        return min(count, len(self.waiting))

    def together(self, reading: Sequence[BeingRead], count: int, most: int) -> int:
        shadow, held = Feed(self._described(len(self.waiting)), deque(self.waiting)), list(reading)
        while len(held) - len(reading) < count and (found := shadow.given(held, most)) is not None:
            held.append(BeingRead(found[1].size, found[2]))
        return len(held) - len(reading)

    def _described(self, start: int) -> Iterator[tuple[int, A]]:
        place = start
        while self.ahead(place + 1) > place:
            yield self.waiting[place]
            place += 1

    def given(self, reading: Sequence[BeingRead], most: int) -> tuple[int, A, int | None] | None:
        if not self.ahead(1):
            return None
        first = self.waiting[0]
        if _fits(reading, first[1].size, most):
            return *self.waiting.popleft(), None
        room = _room(reading, first, most)
        if (place := _passing(islice(self.waiting, 1, self.ahead(MOST_LOOKED_AHEAD)), room)) is None:
            return None
        at, asked = self.waiting[place]
        del self.waiting[place]
        return at, asked, first[0]

    def back(self, at: int, asked: A) -> bool:
        if at in self.again:
            return False
        self.again.add(at)
        self.waiting.appendleft((at, asked))
        return True

    def behind(self, at: int, asked: A) -> bool:
        if at in self.hung:
            return False
        self.hung.add(at)
        self.waiting.append((at, asked))
        return True
