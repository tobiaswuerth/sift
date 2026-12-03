import os
from collections.abc import Callable, Generator, Iterable, Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from functools import partial
from pathlib import Path

from sift.app.filing import Readers
from sift.domain.text.documents import Convert
from sift.ingest.files import at_most
from sift.ingest.pictures import picture
from sift.ingest.readers import ReadWhole, read_file, reading_files
from sift.ingest.sandbox import FileReading, OpenReading, OpenReadOne, Picturing, plainly
from tests.mails import convert

LATER_NS = 2**62


def later() -> int:
    return LATER_NS


def _one_by_one[A, B](read: Callable[[A], B], asked: Iterable[A]) -> Iterator[tuple[int, B]]:
    return enumerate(map(read, asked))


@contextmanager
def in_process(opened: OpenReadOne = reading_files) -> Generator[FileReading]:
    with opened() as read:
        yield partial(_one_by_one, read)


@contextmanager
def pictured_here() -> Generator[Picturing]:
    yield partial(_one_by_one, picture)


def reading(whole: ReadWhole = at_most, converting: Convert = convert) -> OpenReading:
    return partial(in_process, plainly(partial(read_file, whole=whole, converting=converting)))


LATER = Readers(clock=later)


@dataclass(slots=True)
class Looked:
    asked: list[Path] = field(default_factory=list[Path])

    def __call__(self, path: Path) -> bool:
        self.asked.append(path)
        return os.path.lexists(path)
