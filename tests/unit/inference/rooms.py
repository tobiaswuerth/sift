import threading
from collections.abc import Callable, Iterator
from dataclasses import dataclass, field
from typing import cast, final, override

import numpy as np
import torch
from transformers import BatchEncoding, PreTrainedTokenizerBase

from sift.inference.accelerator import GIB, Device, Machine
from sift.inference.held import Embedder, Loaded, Ranker
from sift.inference.local import Local, LocalHost
from tests.devices import FakeCuda
from tests.waits import WAITED


@dataclass(slots=True)
class InTurn:
    turned: threading.Condition = field(default_factory=threading.Condition)
    taken: int = 0
    served: int = 0

    def __enter__(self) -> None:
        with self.turned:
            ticket = self.taken
            self.taken += 1
            assert self.turned.wait_for(lambda: self.served == ticket, WAITED)

    def __exit__(self, *_: object) -> None:
        with self.turned:
            self.served += 1
            self.turned.notify_all()

    def waiting(self) -> int:
        with self.turned:
            return self.taken - self.served - 1

    def lock(self) -> threading.Lock:
        return cast("threading.Lock", cast("object", self))


@dataclass(eq=False)
class Movable:
    on: str
    dtype: torch.dtype
    moves: list[str] = field(default_factory=list[str])
    asked: list[tuple[object, ...]] = field(default_factory=list[tuple[object, ...]])
    max_seq_length: int | None = 512
    tokenizer: object = None
    refusals: dict[str, BaseException] = field(default_factory=dict[str, BaseException])
    cuda: FakeCuda | None = None
    size: int = 0
    most_batch: int | None = None
    preparing: Callable[[list[str]], None] | None = None
    heard: Callable[[str, list[str]], None] | None = None

    def to(self, device: str) -> "Movable":
        if device in self.refusals:
            raise self.refusals.pop(device)
        self.moves.append(device)
        self.on = device
        self.held()
        return self

    def held(self) -> None:
        if self.cuda is not None and self.on == "cuda":
            self.cuda.allocate(self.size)

    def modules(self) -> Iterator[object]:
        return iter(())

    def get_embedding_dimension(self) -> int:
        return 4

    prompts: dict[str, str] = field(default_factory=dict[str, str])
    default_prompt_name: str | None = None
    truncate_dim: int | None = None

    @property
    def device(self) -> torch.device:
        return torch.device("cpu")

    @property
    def modalities(self) -> list[str]:
        return ["text"]

    def preprocess(
        self, inputs: list[str] | list[dict[str, str]], prompt: str | None = None, *, task: str
    ) -> dict[str, object]:
        texts = [each if isinstance(each, str) else each["text"] for each in inputs]
        if self.preparing is not None:
            self.preparing(texts)
        if isinstance(self.tokenizer, Borrowing):
            self.tokenizer(texts, padding=True, truncation="longest_first", max_length=self.max_seq_length)
        return {"texts": texts, "prompt": prompt, "task": task}

    def __call__(self, features: dict[str, object], *, task: str) -> dict[str, torch.Tensor]:
        inputs = cast("list[str]", features["texts"])
        self.asked.append((self.on, inputs, task))
        if self.heard is not None:
            self.heard(task, inputs)
        return {"sentence_embedding": torch.ones((len(inputs), 4)) / 2}

    def predict(
        self, inputs: list[tuple[str, str]], *, batch_size: int, show_progress_bar: bool, activation_fn: torch.nn.Module
    ) -> object:
        self.asked.append((self.on, inputs, batch_size, show_progress_bar, activation_fn))
        if self.heard is not None:
            self.heard("rerank", [text for _, text in inputs])
        if self.most_batch is not None and batch_size > self.most_batch:
            raise torch.OutOfMemoryError("CUDA out of memory. Tried to allocate 1.00 GiB")
        return np.zeros(len(inputs), np.float32)


@final
@dataclass(eq=False)
class Borrowing(PreTrainedTokenizerBase):
    reading: Callable[[list[str]], None]
    lock: threading.Lock = field(default_factory=threading.Lock)
    settings: dict[str, object] | None = None
    overlaps: list[tuple[dict[str, object], dict[str, object]]] = field(
        default_factory=list[tuple[dict[str, object], dict[str, object]]]
    )

    @override
    def __call__(self, *texts: object, **settings: object) -> BatchEncoding:
        read = cast("list[str]", texts[0])
        self._borrowed(settings)
        try:
            self.reading(read)
        finally:
            with self.lock:
                self.settings = None
        return BatchEncoding({"input_ids": [[0] * len(each) for each in read]})

    def _borrowed(self, settings: dict[str, object]) -> None:
        with self.lock:
            if self.settings is not None:
                self.overlaps.append((self.settings, settings))
                raise RuntimeError("Already borrowed")
            self.settings = settings


@dataclass(slots=True)
class Room:
    now: float = 0.0
    cuda: FakeCuda = field(default_factory=lambda: FakeCuda(free=20 * GIB, total=24 * GIB))
    threads: list[int] = field(default_factory=list[int])
    loaded: list[Movable] = field(default_factory=list[Movable])
    emptied: list[str] = field(default_factory=list[str])
    model_size: int = 0

    def _made(self, device: Device) -> Movable:
        made = Movable(device.name, device.dtype, cuda=self.cuda, size=self.model_size)
        made.held()
        self.loaded.append(made)
        return made

    def embedder(self, _name: str, device: Device) -> Loaded:
        return Loaded(cast("Embedder", self._made(device)), 4)

    def ranker(self, _name: str, device: Device) -> Ranker:
        return cast("Ranker", self._made(device))

    def _emptied(self) -> None:
        self.emptied.append("cuda")
        self.cuda.empty_cache()

    def local(self, *, gpu: bool = True) -> Local:
        self.cuda.available = gpu
        machine = Machine(self.cuda, lambda: False, lambda: gpu, "13.0", self.threads.append)
        caches = {"cuda": self._emptied}
        host = LocalHost(machine, lambda: self.now, self.embedder, self.ranker, caches)
        return Local("an-embedder", "a-reranker", host=host)
