import threading
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path

from sift.domain.codec.codes import Floats, Halves
from sift.inference.hub import pinned
from sift.inference.loading import Deferred, Resting
from sift.inference.prepared import ModelsPrepared
from tests.models import Hashed
from tests.unit.inference.rooms import InTurn
from tests.waits import crossed, joined, until


@dataclass(slots=True)
class Crowded:
    arrived: threading.Barrier
    builds: list[tuple[str, str, str | None]] = field(default_factory=list[tuple[str, str, str | None]])
    calls: int = 0
    lock: threading.Lock = field(default_factory=threading.Lock)
    beside: InTurn | None = None

    def local(self, model: str, reranker: str, gpus: str | None) -> Resting:
        with self.lock:
            self.builds.append((model, reranker, gpus))
        assert until(self._joined)
        return Watched(self)

    def _joined(self) -> bool:
        with self.lock:
            return self.beside is None or len(self.builds) > 1 or self.beside.waiting() > 0

    def entered(self) -> None:
        with self.lock:
            self.calls += 1


@dataclass(frozen=True, slots=True)
class Watched:
    crowded: Crowded
    inner: Hashed = field(default_factory=Hashed)

    @property
    def name(self) -> str:
        return self.inner.name

    def prepare(self) -> ModelsPrepared:
        return self.inner.prepare()

    def prepare_many(self) -> ModelsPrepared:
        return self.inner.prepare_many()

    def prepare_ranker(self) -> ModelsPrepared:
        return self.inner.prepare_ranker()

    def encode(self, texts: Sequence[str], *, query: bool) -> Halves:
        self.crowded.entered()
        return self.inner.encode(texts, query=query)

    def rerank(self, query: str, texts: Sequence[str]) -> Floats:
        return self.inner.rerank(query, texts)

    def release_idle(self) -> bool:
        self.crowded.entered()
        return True


def test_models_shared_by_threads_are_built_once_while_the_others_wait_for_the_build() -> None:
    lock = InTurn()
    crowded = Crowded(threading.Barrier(8), beside=lock)
    shared = Deferred("model", "reranker", None, loader=lambda: crowded, lock=lock.lock())

    def use() -> None:
        crossed(crowded.arrived, 30)
        for _ in range(20):
            shared.encode(["dark matter"], query=True)

    threads = [threading.Thread(target=use) for _ in range(8)]
    for thread in threads:
        thread.start()
    for thread in threads:
        joined(thread, 60)
    assert (crowded.builds, crowded.calls) == ([("model", "reranker", None)], 160)


def test_idle_models_are_let_go_of_beside_their_use_and_none_are_built_to_let_go_of() -> None:
    crowded = Crowded(threading.Barrier(8))
    shared = Deferred("model", "reranker", None, loader=lambda: crowded)
    assert (shared.release_idle(), crowded.builds) == (False, [])
    shared.encode(["dark matter"], query=True)

    def use(n: int) -> None:
        crossed(crowded.arrived, 30)
        for _ in range(20):
            assert shared.release_idle() if n % 2 else len(shared.encode(["halo"], query=True)) == 1

    threads = [threading.Thread(target=use, args=(n,)) for n in range(8)]
    for thread in threads:
        thread.start()
    for thread in threads:
        joined(thread, 60)
    assert crowded.calls == 161


def test_models_closed_let_go_of_what_was_built_and_are_built_again_when_used() -> None:
    crowded = Crowded(threading.Barrier(1))
    shared = Deferred("model", "reranker", None, loader=lambda: crowded)
    shared.close()
    shared.encode(["dark matter"], query=True)
    shared.close()
    assert (shared.built, shared.release_idle()) == (None, False)
    shared.encode(["halo"], query=True)
    assert crowded.builds == [("model", "reranker", None)] * 2
    assert shared.prepare_many() == ModelsPrepared(("compiled",), built=True)


def test_models_keep_the_name_they_were_first_named_by_while_their_folder_changes(tmp_path: Path) -> None:
    folder = tmp_path / "model"
    folder.mkdir()
    (folder / "config.json").write_bytes(b"{}")
    shared = Deferred(str(folder), "reranker", None, loader=lambda: Crowded(threading.Barrier(1)))
    named = shared.name
    (folder / "config.json").write_bytes(b'{"changed": true}')
    assert (shared.name, pinned(str(folder)) != named) == (named, True)
