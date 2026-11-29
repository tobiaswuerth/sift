import itertools
import logging
import threading
import warnings
from collections import Counter
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field, replace
from functools import partial
from pathlib import Path
from typing import TYPE_CHECKING

import pytest
import torch

from sift.domain.codec.codes import Floats, Halves
from sift.inference import local, ocr
from sift.inference.held import Embedder
from sift.inference.hub import pinned
from sift.inference.loading import REDIRECTS, Deferred, LocalLoader, OcrModule, Resting, ocr_module
from sift.inference.local import IDLE_SECONDS, WARM_TEXT, Local
from sift.inference.prepared import ModelsPrepared
from tests.models import Hashed
from tests.unit.inference.rooms import Borrowing, Movable, Room
from tests.unit.inference.states import placed
from tests.waits import crossed, joined, paused, still_running, until

if TYPE_CHECKING:
    from sift.inference.accelerator import Device


@dataclass(slots=True)
class Crowded:
    arrived: threading.Barrier
    builds: list[tuple[str, str, str | None]] = field(default_factory=list[tuple[str, str, str | None]])
    calls: int = 0
    lock: threading.Lock = field(default_factory=threading.Lock)

    def local(self, model: str, reranker: str, gpus: str | None) -> Resting:
        with self.lock:
            self.builds.append((model, reranker, gpus))
        return Watched(self)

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


def test_models_shared_by_threads_are_built_once() -> None:
    crowded = Crowded(threading.Barrier(8))
    shared = Deferred("model", "reranker", None, loader=lambda: crowded)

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


def test_the_note_pytorch_logs_on_a_mac_as_the_models_load_is_silenced() -> None:
    ocr_module()
    assert logging.getLogger(REDIRECTS).getEffectiveLevel() == logging.ERROR


def test_pytorch_s_warning_of_a_virtual_mac_s_gpu_goes_unheard_once_the_models_load_and_others_are_heard() -> None:
    ocr_module()
    warnings.warn("Skipping device Apple Paravirtual device that does not support Metal 2.0", UserWarning, stacklevel=1)
    with pytest.warns(UserWarning, match="MPS is deprecated"):
        warnings.warn("MPS is deprecated", UserWarning, stacklevel=1)


def test_the_modules_loaded_late_are_what_loading_takes_them_for() -> None:
    loader: LocalLoader = local
    reader: OcrModule = ocr
    assert (loader.local, ocr_module()) == (local.local, reader)


def test_models_keep_the_name_they_were_first_named_by_while_their_folder_changes(tmp_path: Path) -> None:
    folder = tmp_path / "model"
    folder.mkdir()
    (folder / "config.json").write_bytes(b"{}")
    shared = Deferred(str(folder), "reranker", None, loader=lambda: Crowded(threading.Barrier(1)))
    named = shared.name
    (folder / "config.json").write_bytes(b'{"changed": true}')
    assert (shared.name, pinned(str(folder)) != named) == (named, True)


@dataclass(frozen=True, slots=True)
class Lent:
    held: Local

    def local(self, model: str, reranker: str, gpus: str | None) -> Resting:
        assert (model, reranker, gpus) == ("model", "reranker", None)
        return self.held


PASSAGES = tuple(f"passage {'x' * n}" for n in range(6, 0, -1))


def shared_in(room: Room) -> tuple[Deferred, Local]:
    held = room.local()
    shared = Deferred("model", "reranker", None, loader=lambda: Lent(held))
    shared.encode(["a first question"], query=True)
    held.state = replace(placed(held), batch=2)
    return shared, held


def beside(use: Callable[[], object], done: threading.Event) -> threading.Thread:
    def used() -> None:
        use()
        done.set()

    thread = threading.Thread(target=used)
    thread.start()
    return thread


def asked_between(room: Room, held: Local, use: Callable[[], object]) -> list[threading.Thread]:
    asking = list[threading.Thread]()

    def heard(_: str, inputs: list[str]) -> None:
        if inputs == list(PASSAGES[:2]):
            asking.append(beside(use, threading.Event()))
            assert until(lambda: held.turns.asking == 1)

    room.loaded[0].heard = heard
    return asking


def test_a_question_asked_while_passages_embed_waits_for_their_batch_and_is_embedded_before_the_next() -> None:
    room = Room()
    shared, held = shared_in(room)
    asking = asked_between(room, held, lambda: shared.encode(["a question"], query=True))
    assert shared.encode(PASSAGES, query=False).shape == (6, 4)
    joined(asking[0])
    assert [(task, inputs) for _, inputs, task in room.loaded[0].asked] == [
        ("query", ["a first question"]),
        ("document", list(PASSAGES[:2])),
        ("query", ["a question"]),
        ("document", list(PASSAGES[2:4])),
        ("document", list(PASSAGES[4:])),
    ]


def test_passages_are_reranked_between_two_batches_of_passages_embedding() -> None:
    room = Room()
    shared, held = shared_in(room)
    asking = asked_between(room, held, lambda: shared.rerank("a question", ["a passage"]))
    shared.encode(PASSAGES, query=False)
    joined(asking[0])
    assert [asked[1] for asked in room.loaded[0].asked] == [
        ["a first question"],
        *map(list, itertools.batched(PASSAGES, 2)),
    ]
    assert [asked[1] for asked in room.loaded[1].asked] == [[("a question", "a passage")]]


def test_models_let_go_of_while_passages_embed_are_back_on_the_gpu_for_their_next_batch() -> None:
    room = Room()
    shared, held = shared_in(room)

    def rested() -> bool:
        room.now = IDLE_SECONDS
        return shared.release_idle()

    asking = asked_between(room, held, rested)
    shared.encode(PASSAGES, query=False)
    joined(asking[0])
    assert ([on for on, *_ in room.loaded[0].asked], room.loaded[0].moves) == (["cuda"] * 4, ["cpu", "cuda"])


@dataclass(slots=True)
class OnTheDevice:
    lock: threading.Lock = field(default_factory=threading.Lock)
    running: int = 0
    most: int = 0
    tasks: list[str] = field(default_factory=list[str])
    ended_on: set[str] = field(default_factory=set[str])

    def heard(self, model: Movable, task: str, _: list[str]) -> None:
        with self.lock:
            self.running += 1
            self.most = max(self.most, self.running)
            self.tasks.append(task)
        paused(0.001)
        with self.lock:
            self.running -= 1
            self.ended_on.add(model.on)


def rounds[T](start: threading.Barrier, use: Callable[[], T], times: int, answers: list[T]) -> threading.Thread:
    def used() -> None:
        crossed(start)
        answers.extend(use() for _ in range(times))

    thread = threading.Thread(target=used)
    thread.start()
    return thread


def test_questions_reranks_embeds_and_releases_at_once_run_one_forward_at_a_time_on_the_gpu_and_all_answer() -> None:
    room = Room()
    shared, held = shared_in(room)
    shared.rerank("a first question", ["a passage"])
    held.host = replace(held.host, clock=partial(next, itertools.count(IDLE_SECONDS, IDLE_SECONDS)))
    device = OnTheDevice()
    for model in room.loaded:
        model.heard = partial(device.heard, model)
    start = threading.Barrier(8)
    asked, ranked, embedded = (list[tuple[int, ...]]() for _ in range(3))
    released = list[tuple[bool, tuple[int, ...]]]()

    def question() -> tuple[int, ...]:
        return shared.encode(["a question"], query=True).shape

    def rested_and_asked() -> tuple[bool, tuple[int, ...]]:
        paused(0.001)
        return shared.release_idle(), question()

    threads = [
        *(rounds(start, question, 10, asked) for _ in range(3)),
        *(rounds(start, lambda: shared.rerank("a question", ["one", "two"]).shape, 10, ranked) for _ in range(2)),
        *(rounds(start, lambda: shared.encode(PASSAGES, query=False).shape, 3, embedded) for _ in range(2)),
        rounds(start, rested_and_asked, 10, released),
    ]
    for thread in threads:
        joined(thread, 60)
    assert (device.most, Counter(device.tasks)) == (1, {"query": 40, "rerank": 20, "document": 18})
    assert (asked, ranked, embedded, released) == ([(1, 4)] * 30, [(2,)] * 20, [(6, 4)] * 6, [(True, (1, 4))] * 10)
    assert {on for model in room.loaded for on, *_ in model.asked} | device.ended_on == {"cuda"}
    assert [model.moves for model in room.loaded] == [["cpu", "cuda"] * 10] * 2


COMMITTED = "owner/model@" + "0" * 40


def compiles_anywhere(_: "Device") -> bool:
    return True


@dataclass(frozen=True, slots=True)
class Compiling:
    shared: Deferred
    prepared: ModelsPrepared
    compiled: list[str]


def compiling_beside(room: Room, during: Callable[[Deferred], object]) -> Compiling:
    shared, held = shared_in(room)
    compiled = list[str]()

    def compiler(model: Embedder) -> Callable[..., Mapping[str, torch.Tensor]]:
        def forward(features: dict[str, object], *, task: str) -> Mapping[str, torch.Tensor]:
            compiled.append(task)
            if len(compiled) == 1:
                joined(beside(partial(during, shared), threading.Event()), 5)
            return model(features, task=task)

        return forward

    held.model, held.host = COMMITTED, replace(held.host, compiler=compiler, compiles=compiles_anywhere)
    return Compiling(shared, shared.prepare_many(), compiled)


def asked(shared: Deferred) -> Halves:
    return shared.encode(["a question"], query=True)


def test_questions_are_embedded_by_the_model_as_it_is_while_it_compiles() -> None:
    room = Room()
    found = compiling_beside(room, asked)
    found.shared.encode(PASSAGES[:2], query=False)
    assert (found.prepared.built, found.compiled) == (True, ["document", "document"])
    assert [task for *_, task in room.loaded[0].asked] == ["query", "query", "document", "document"]


def test_a_model_idle_while_it_compiles_stays_on_the_gpu_and_embeds_compiled_then_rests_once_idle_again() -> None:
    room = Room()
    released = list[bool]()

    def rested(shared: Deferred) -> None:
        room.now = IDLE_SECONDS
        released.append(shared.release_idle())

    found = compiling_beside(room, rested)
    found.shared.encode(PASSAGES[:2], query=False)
    assert (released, found.prepared.built, found.compiled) == ([False], True, ["document", "document"])
    assert ([on for on, *_ in room.loaded[0].asked], room.loaded[0].moves) == (["cuda"] * 3, [])
    room.now = 2 * IDLE_SECONDS
    assert (found.shared.release_idle(), room.loaded[0].moves) == (True, ["cpu"])


def as_it_is(model: Embedder) -> Callable[..., Mapping[str, torch.Tensor]]:
    return model


def asked_while_read(shared: Deferred, first: list[str]) -> tuple[Borrowing, list[threading.Thread]]:
    asking = list[threading.Thread]()

    def reading(texts: list[str]) -> None:
        if texts == first and not asking:
            asking.append(beside(partial(asked, shared), threading.Event()))
            still_running(asking[0], 0.2)

    return Borrowing(reading), asking


def test_a_question_asked_while_passages_are_tokenized_waits_for_the_tokenizer() -> None:
    room = Room()
    shared, _ = shared_in(room)
    tokenizer, asking = asked_while_read(shared, list(PASSAGES[:2]))
    room.loaded[0].tokenizer = tokenizer
    assert shared.encode(PASSAGES, query=False).shape == (6, 4)
    joined(asking[0])
    assert tokenizer.overlaps == []


def test_a_question_asked_while_a_compile_tokenizes_its_warm_up_waits_for_the_tokenizer() -> None:
    room = Room()
    shared, held = shared_in(room)
    tokenizer, asking = asked_while_read(shared, [WARM_TEXT] * 2)
    room.loaded[0].tokenizer = tokenizer
    held.model, held.host = COMMITTED, replace(held.host, compiler=as_it_is, compiles=compiles_anywhere)
    assert shared.prepare_many().built is True
    joined(asking[0])
    assert tokenizer.overlaps == []
