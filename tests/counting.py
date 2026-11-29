from collections.abc import Callable, Iterable, Mapping, Sequence
from dataclasses import dataclass, field
from typing import Self, cast, override

import numpy as np
from numpy.typing import NDArray

from sift.domain.arrays import Ids
from sift.domain.codec.codes import Halves
from sift.retrieval.vector.nearest import Coded
from sift.storage.database import Reading
from sift.storage.vectors import documents_embedded, vectors_of


@dataclass(slots=True)
class VectorReads:
    read: list[int] = field(default_factory=list[int])

    def __call__(self, transaction: Reading, chunks: Ids) -> tuple[Ids, Halves]:
        self.read.append(len(chunks))
        return vectors_of(transaction, chunks)


@dataclass(slots=True)
class DocumentCounts:
    counted: list[tuple[int, int]] = field(default_factory=list[tuple[int, int]])

    def __call__(self, transaction: Reading, most: int) -> int:
        self.counted.append((most, documents_embedded(transaction, most)))
        return self.counted[-1][1]


def held_ids(held: Coded) -> Ids:
    return np.concatenate([np.zeros(0, np.int64), *(part.values for part in held.id_parts)])


@dataclass(slots=True)
class Tally:
    elements: int = 0
    untallied_keys: int = 0

    def indexed(self, key: object) -> None:
        self.elements += _elements_of(key)
        self.untallied_keys += int(isinstance(key, np.ndarray) and not isinstance(key, Tallied))


class Tallied(np.ndarray[tuple[int, ...], np.dtype[np.int64]]):
    tally: Tally

    def __new__(cls, values: NDArray[np.generic], _tally: Tally, /) -> Self:
        return values.view(cls)

    def __init__(self, _values: NDArray[np.generic], tally: Tally, /) -> None:
        self.tally = tally

    @override
    def __array_finalize__(self, obj: object, /) -> None:
        self.tally = obj.tally if isinstance(obj, Tallied) else Tally()

    @override
    def __array_ufunc__(self, ufunc: np.ufunc, method: str, /, *inputs: object, **kwargs: object) -> object:
        self.tally.elements += _elements(inputs)
        return self.tallied(cast("Callable[..., object]", getattr(ufunc, method))(*_plain(inputs), **kwargs))

    @override
    def __array_function__(
        self, func: Callable[..., object], types: Iterable[type], args: Iterable[object], kwargs: Mapping[str, object]
    ) -> object:
        self.tally.elements += _elements(args)
        return self.tallied(func(*_plain(args), **kwargs))

    @override
    def __getitem__(self, key: object, /) -> NDArray[np.int64]:
        self.tally.indexed(key)
        return super().__getitem__(cast("NDArray[np.integer | np.bool]", key))

    @override
    def __setitem__(self, key: object, value: object, /) -> None:
        self.tally.indexed(key)
        super().__setitem__(cast("NDArray[np.integer | np.bool]", key), cast("NDArray[np.int64]", value))

    def tallied(self, value: object) -> object:
        if isinstance(value, list | tuple):
            return [self.tallied(each) for each in cast("Sequence[object]", value)]
        if not isinstance(value, np.ndarray) or isinstance(value, Tallied):
            return value
        return Tallied(value, self.tally)


def _elements(values: Iterable[object]) -> int:
    return sum(_elements_of(each) for each in values)


def _elements_of(value: object) -> int:
    if isinstance(value, list | tuple):
        return _elements(cast("Sequence[object]", value))
    return value.size if isinstance(value, np.ndarray) else 0


def _plain(values: Iterable[object]) -> tuple[object, ...]:
    return tuple(_plain_of(each) for each in values)


def _plain_of(value: object) -> object:
    if isinstance(value, list | tuple):
        return _plain(cast("Sequence[object]", value))
    return value.view(np.ndarray) if isinstance(value, Tallied) else value
