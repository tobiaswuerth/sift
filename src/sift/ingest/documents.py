from collections.abc import Callable, Generator
from contextlib import AbstractContextManager, ExitStack, contextmanager
from dataclasses import dataclass
from typing import TYPE_CHECKING, Protocol

from sift.domain.text.documents import Conversion, Convert
from sift.late import late

CONVERTER = "sift.ingest.converter"

type OpenConvert = Callable[[], AbstractContextManager[Convert]]


class Converter(Protocol):
    def converting(self) -> AbstractContextManager[Convert]: ...


def _loaded() -> AbstractContextManager[Convert]:
    return late(CONVERTER, Converter).converting()


@dataclass(slots=True)
class _LoadedForTheFirst:
    held: ExitStack
    load: OpenConvert
    loaded: Convert | None = None

    def __call__(self, raw: bytes, name: str) -> Conversion:
        if self.loaded is None:
            self.loaded = self.held.enter_context(self.load())
        return self.loaded(raw, name)


@contextmanager
def converting(load: OpenConvert = _loaded) -> Generator[Convert]:
    with ExitStack() as held:
        yield _LoadedForTheFirst(held, load)


if TYPE_CHECKING:
    from sift.ingest import converter as _converter

    _CONVERTER: Converter = _converter
