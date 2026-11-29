import itertools
import tempfile
from collections.abc import Generator, Iterable, Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from random import Random

from hypothesis import given
from hypothesis import strategies as st

from sift.api.collections import AddCollection
from sift.api.events import Event, FilesKept
from sift.api.indexing import IndexCollections
from sift.app.collections import add
from sift.app.filing import Limits, Readers
from sift.app.indexing import index
from sift.domain.text.documents import Conversion, Converted, Outcome
from sift.ingest.readers import ToRead, read_file
from sift.ingest.sandbox import FileReading, Lull, OpenReading
from sift.storage.catalog import known_collections
from sift.storage.documents import sources
from sift.storage.store import read_store
from tests.examples import few
from tests.files import write
from tests.later import later

files_of = st.lists(st.tuples(st.sampled_from([".pdf", ".md"]), st.integers(0, 40)), min_size=1, max_size=12)
limits_of = st.builds(
    Limits,
    first_files_a_write=st.integers(1, 4),
    most_files_a_write=st.integers(1, 5),
    most_bytes_a_write=st.integers(1, 80),
)


def _paper(_raw: bytes, _name: str) -> Conversion:
    return Converted("# Paper\n\nwords\n")


def _shuffled(order: Random) -> OpenReading:
    @contextmanager
    def opened() -> Generator[FileReading]:
        def read(asked: Iterable[ToRead]) -> Iterator[tuple[int, Outcome] | Lull]:
            found = [(at, read_file(each, converting=_paper)) for at, each in enumerate(asked)]
            order.shuffle(found)
            for each in found:
                yield order.choice(list(Lull))
                yield each

        yield read

    return opened


@dataclass(slots=True)
class _Writes:
    home: Path
    kept: list[int] = field(default_factory=list[int])
    writes: list[dict[str, int]] = field(default_factory=list[dict[str, int]])

    def heard(self, event: Event) -> None:
        if isinstance(event, FilesKept):
            (one,) = known_collections(self.home)
            with read_store(one.store, one.id) as transaction:
                held = {path: source.size for path, source in sources(transaction).items()}
            before = {path for each in self.writes for path in each}
            self.writes.append({path: size for path, size in held.items() if path not in before})
            self.kept.append(event.files)


def _first_files(limits: Limits) -> int:
    return min(limits.first_files_a_write, limits.most_files_a_write)


@few(25)
@given(files_of, limits_of, st.randoms(use_true_random=False))
def test_every_file_is_kept_once_in_writes_within_their_limits_whatever_order_the_readers_answer_in(
    files: list[tuple[str, int]], limits: Limits, order: Random
) -> None:
    with tempfile.TemporaryDirectory() as folder:
        root, home = Path(folder) / "papers", Path(folder) / "home"
        for at, (kind, pad) in enumerate(files):
            write(root / f"f{at}{kind}", ("%PDF-1.4 " if kind == ".pdf" else "# Note\n") + "x" * pad)
        add(home, AddCollection(str(root)))
        writes = _Writes(home)
        _ = index(home, IndexCollections(), writes.heard, limits, Readers(clock=later, files=_shuffled(order)))
    names = [f"f{at}{kind}" for at, (kind, _) in enumerate(files)]
    assert sorted(path for each in writes.writes for path in each) == sorted(names)
    assert writes.kept == list(itertools.accumulate(len(each) for each in writes.writes))
    most = [_first_files(limits), *[limits.most_files_a_write] * len(writes.writes)]
    assert all(len(each) <= room for each, room in zip(writes.writes, most, strict=False))
    assert all(len(each) == 1 or sum(each.values()) <= limits.most_bytes_a_write for each in writes.writes)
