import importlib.util
import time
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field, replace
from functools import partial
from typing import NamedTuple, cast

import numpy as np
import torch
from huggingface_hub.utils import enable_progress_bars
from sentence_transformers import CrossEncoder, SentenceTransformer
from sentence_transformers.sentence_transformer.modules import Transformer
from transformers import PreTrainedTokenizerBase
from transformers.utils import logging as transformers_logging

from sift.domain.codec.codes import MOST_BITS, Floats, Halves
from sift.inference.accelerator import CACHES, MACHINE, Device, Machine, emptied, placed, too_large
from sift.inference.batches import Attempt, BatchShape, in_batches
from sift.inference.held import (
    Capped,
    Embedder,
    Forward,
    HeldState,
    InRam,
    Loaded,
    OnDevice,
    Ranker,
    Tokenizer,
    Unplaced,
    idle_since,
    movables,
    rested,
    woken,
)
from sift.inference.hub import RERANK_MODEL, hub, pinned
from sift.inference.markers import as_text, markers, processor_of
from sift.inference.pairing import read_unpaired
from sift.inference.prepared import ModelsPrepared
from sift.inference.turns import Turn, Turns, turned
from sift.inference.unavailable import cache_first, first_line, loading, within_memory

MOST_TOKENS = 1024
MOST_CHARS_PER_TOKEN = 8
QUERY_PROMPTS = ("query",)
DOCUMENT_PROMPTS = ("document", "passage", "corpus")
IDLE_SECONDS = 300.0
RESTS = "cuda"
PINNED = frozenset({"cuda"})
MEDIA = frozenset({"image", "audio", "video"})
WARM_TEXT = "word " * 256
COMPILED = "{model} was compiled for the GPU in {seconds:.0f} s, as each process does before it embeds many passages"
UNCOMPILED = "{model} could not be compiled, so it runs as it is: {problem}"
RAM = "cpu"


def width_of(name: str, found: int | None) -> int:
    if found is None:
        raise ValueError(f"{name} says not how wide its vectors are: name an embedding model")
    if found > MOST_BITS:
        raise ValueError(f"{name} makes vectors of {found:,} numbers, and sift codes at most {MOST_BITS:,}")
    return found


def this_device(gpus: str | None = None, machine: Machine = MACHINE) -> Device:
    transformers_logging.disable_progress_bar()
    enable_progress_bars()
    return placed(machine, gpus)


def _capped[T: Capped](model: T) -> T:
    model.max_seq_length = min(model.max_seq_length or MOST_TOKENS, MOST_TOKENS)
    return model


def _reading_capped(model: Embedder) -> Embedder:
    for module in model.modules():
        if isinstance(module, Transformer):
            _capped(module)
    return model


def _embedder(name: str, device: Device) -> Loaded:
    repository, revision = hub(name)

    def load(*, local_files_only: bool) -> Loaded:
        model = SentenceTransformer(
            repository,
            device=device.name,
            revision=revision,
            model_kwargs={"dtype": device.dtype},
            local_files_only=local_files_only,
        )
        held = _reading_capped(cast("Embedder", cast("object", model.eval())))
        return Loaded(held, width_of(name, held.get_embedding_dimension()))

    return loading(name, device, partial(cache_first, load))


def _ranker(name: str, device: Device) -> Ranker:
    pinned(name)
    repository, revision = hub(name)

    def load(*, local_files_only: bool) -> Ranker:
        model = CrossEncoder(
            repository,
            device=device.name,
            revision=revision,
            model_kwargs={"dtype": device.dtype},
            local_files_only=local_files_only,
        )
        return _capped(cast("Ranker", model))

    return loading(name, device, partial(cache_first, load))


def _counting(tokenizer: object) -> Tokenizer:
    return cast("Tokenizer", tokenizer)


def _lengths(tokenizer: object, texts: list[str]) -> list[int]:
    if not isinstance(tokenizer, PreTrainedTokenizerBase) or not texts:
        return [len(text) for text in texts]
    counted = _counting(tokenizer)(texts, truncation=True, max_length=MOST_TOKENS)
    return [len(ids) for ids in counted["input_ids"]]


def _prompt(model: Embedder, *, query: bool) -> str | None:
    named = next((name for name in (QUERY_PROMPTS if query else DOCUMENT_PROMPTS) if name in model.prompts), None)
    name = named or model.default_prompt_name
    return None if name is None else model.prompts.get(name)


def _task(*, query: bool) -> str:
    return "query" if query else "document"


class Tokenized(NamedTuple):
    features: dict[str, object]
    size: int


def _pinned(value: object) -> object:
    return value.pin_memory() if isinstance(value, torch.Tensor) else value


def _markers(model: Embedder) -> frozenset[str]:
    held = [markers(processor_of(module)) for module in model.modules() if isinstance(module, Transformer)]
    return frozenset[str]().union(*held)


def _named(model: Embedder, texts: list[str]) -> list[str] | list[dict[str, str]]:
    return texts if MEDIA.isdisjoint(model.modalities) else [{"text": text} for text in texts]


def _prepared(model: Embedder, texts: list[str], *, query: bool, pinned: bool) -> Tokenized:
    read = as_text(texts, _markers(model))
    found = model.preprocess(_named(model, read), prompt=_prompt(model, query=query), task=_task(query=query))
    return Tokenized({key: _pinned(value) for key, value in found.items()} if pinned else found, len(texts))


def _placed(value: object, device: torch.device) -> object:
    return value.to(device, non_blocking=True) if isinstance(value, torch.Tensor) else value


def _run(model: Embedder, forward: Forward, prepared: Tokenized, *, query: bool) -> Floats:
    features = {key: _placed(value, model.device) for key, value in prepared.features.items()}
    with torch.inference_mode():
        found = forward(features, task=_task(query=query))["sentence_embedding"]
        cut = found if model.truncate_dim is None else found[:, : model.truncate_dim]
        return torch.nn.functional.normalize(cut, p=2, dim=1).float().cpu().numpy()


def _compiled(model: Embedder) -> Forward:
    return cast("Forward", torch.compile(model, dynamic=True))


def _compiles(device: Device) -> bool:
    return device.name == "cuda" and importlib.util.find_spec("triton") is not None


def _scored(ranker: Ranker, query: str, texts: list[str], batch: int) -> Floats:
    most = (ranker.max_seq_length or MOST_TOKENS) * MOST_CHARS_PER_TOKEN
    pairs = [(query[:most], text[:most]) for text in texts]
    found = ranker.predict(pairs, batch_size=batch, show_progress_bar=False, activation_fn=torch.nn.Identity())
    return np.asarray(found, np.float32).reshape(-1, 1)


@dataclass(frozen=True, slots=True)
class LocalHost:
    machine: Machine = MACHINE
    clock: Callable[[], float] = time.perf_counter
    embedders: Callable[[str, Device], Loaded] = _embedder
    rankers: Callable[[str, Device], Ranker] = _ranker
    caches: Mapping[str, Callable[[], None]] = CACHES
    compiler: Callable[[Embedder], Forward] = _compiled
    compiles: Callable[[Device], bool] = _compiles
    unpaired: Callable[[], tuple[str, ...]] = read_unpaired


LOCAL_HOST = LocalHost()


def _moved(state: OnDevice | InRam, device: str) -> None:
    for model in movables(state):
        model.to(device)


def _attempt[P](
    turn: Turn,
    device: Device,
    caches: Mapping[str, Callable[[], None]],
    prepare: Callable[[list[str]], P],
    run: Callable[[P], Floats],
) -> Attempt[P]:
    return Attempt(
        prepare, partial(turned, turn, run), too_large, partial(turned, turn, partial(emptied, device), caches)
    )


def _texts(texts: list[str]) -> list[str]:
    return texts


def _woken(name: str, host: LocalHost, state: InRam, where: tuple[Device, float]) -> OnDevice:
    device, now = where
    if device.name != RESTS:
        return OnDevice(device, now)
    try:
        within_memory(name, device.name, partial(_moved, state, device.name))
    except BaseException:
        _moved(state, RAM)
        emptied(device, host.caches)
        raise
    return woken(state, device, now)


def _notices(device: Device) -> tuple[str, ...]:
    return () if device.notice is None else (device.notice,)


@dataclass(slots=True)
class Local:
    model: str
    reranker: str = RERANK_MODEL
    gpus: str | None = None
    host: LocalHost = LOCAL_HOST
    state: HeldState = field(default_factory=Unplaced)
    turns: Turns = field(default_factory=Turns)

    @property
    def name(self) -> str:
        return pinned(self.model)

    def _on(self) -> OnDevice:
        now, state = self.host.clock(), self.state
        if isinstance(state, OnDevice):
            placed = replace(state, used=now)
        elif isinstance(state, InRam):
            placed = _woken(self.model, self.host, state, (this_device(self.gpus, self.host.machine), now))
        else:
            placed = OnDevice(this_device(self.gpus, self.host.machine), now)
        self.state = placed
        return placed

    def release_idle(self) -> bool:
        with self.turns.first():
            compiling = self.turns.compiling.locked()
            state = None if compiling else idle_since(self.state, self.host.clock(), IDLE_SECONDS)
            if state is not None and state.device.busy:
                self.state = Unplaced()
                return True
            if state is None or state.device.name != RESTS:
                return False
            try:
                _moved(state, RAM)
            except BaseException:
                _moved(state, state.device.name)
                raise
            emptied(state.device, self.host.caches)
            self.state = rested(state)
            return True

    def _embedding(self, state: OnDevice) -> tuple[OnDevice, Loaded]:
        loaded = state.embedder or self.host.embedders(self.model, state.device)
        placed = replace(state, embedder=loaded)
        self.state = placed
        return placed, loaded

    def _ranking(self, state: OnDevice) -> tuple[OnDevice, Ranker]:
        ranker = state.ranker or self.host.rankers(self.reranker, state.device)
        placed = replace(state, ranker=ranker)
        self.state = placed
        return placed, ranker

    def prepare(self) -> ModelsPrepared:
        with self.turns.first():
            held = isinstance(self.state, OnDevice) and self.state.embedder is not None
            state, _ = self._embedding(self._on())
        return ModelsPrepared(_notices(state.device), built=not held)

    def prepare_many(self) -> ModelsPrepared:
        with self.turns.compiling:
            with self.turns.held():
                state, loaded = self._embedding(self._on())
            if loaded.compiled is not None or not self.host.compiles(state.device):
                return ModelsPrepared((), built=False)
            started = self.host.clock()
            self.host.machine.threads(state.device.threads)
            try:
                compiled = self.host.compiler(loaded.model)
                warm = [WARM_TEXT] * (state.batch or state.device.batch)
                made = partial(_prepared, loaded.model, query=False, pinned=state.device.name in PINNED)
                _run(loaded.model, compiled, turned(self.turns.reading, made, warm), query=False)
            except RecursionError:
                raise
            except RuntimeError as error:
                said = UNCOMPILED.format(model=self.name, problem=first_line(error))
                return ModelsPrepared((said, *self.host.unpaired()), built=False)
            with self.turns.first():
                self.state = replace(self._on(), embedder=replace(loaded, compiled=compiled))
            seconds = self.host.clock() - started
            return ModelsPrepared((COMPILED.format(model=self.name, seconds=seconds),), built=True)

    def prepare_ranker(self) -> ModelsPrepared:
        with self.turns.first():
            held = isinstance(self.state, OnDevice) and self.state.ranker is not None
            state, _ = self._ranking(self._on())
        return ModelsPrepared(_notices(state.device), built=not held)

    def encode(self, texts: Sequence[str], *, query: bool) -> Halves:
        with self.turns.call(first=query):
            with self.turns.held():
                state, loaded = self._embedding(self._on())

            def run(prepared: Tokenized) -> Floats:
                _, now = self._embedding(self._on())
                compiled = None if query else now.compiled
                forward = compiled if compiled is not None and prepared.size > 1 else now.model
                return _run(now.model, forward, prepared, query=query)

            made = partial(
                turned,
                self.turns.reading,
                partial(_prepared, loaded.model, query=query, pinned=state.device.name in PINNED),
            )
            shape = BatchShape(loaded.width, state.batch or state.device.batch)
            lengths = turned(self.turns.reading, partial(_lengths, loaded.model.tokenizer), list(texts))
            attempt = _attempt(
                self.turns.held if query else self.turns.after, state.device, self.host.caches, made, run
            )
            self.host.machine.threads(state.device.threads)
            found = within_memory(self.model, state.device.name, partial(in_batches, texts, lengths, shape, attempt))
            with self.turns.held():
                now = self._on()
                self.state = replace(now, batch=min(now.batch or found.batch, found.batch))
            return found.rows.astype(np.float16)

    def rerank(self, query: str, texts: Sequence[str]) -> Floats:
        with self.turns.asked():
            with self.turns.held():
                state, _ = self._ranking(self._on())

            def run(part: list[str]) -> Floats:
                now, ranker = self._ranking(self._on())
                return _scored(ranker, query, part, min(len(part), now.rerank_batch))

            shape = BatchShape(1, max(1, len(texts)))
            lengths = [len(text) for text in texts]
            attempt = _attempt(self.turns.held, state.device, self.host.caches, _texts, run)
            self.host.machine.threads(state.device.threads)
            found = within_memory(self.reranker, state.device.name, partial(in_batches, texts, lengths, shape, attempt))
            with self.turns.held():
                now = self._on()
                halved = min(now.rerank_batch, found.batch) if found.batch < shape.batch else now.rerank_batch
                self.state = replace(now, rerank_batch=halved)
            return found.rows.reshape(-1)


def local(model: str, reranker: str = RERANK_MODEL, gpus: str | None = None) -> Local:
    return Local(model, reranker, gpus)
