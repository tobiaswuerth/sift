import http.client
import json
import ssl
import threading
import weakref
from collections.abc import Callable, Sequence
from dataclasses import dataclass, field
from importlib.metadata import version
from typing import cast
from urllib.parse import quote, unquote

import numpy as np

from sift.api.board import WorkerBoard
from sift.api.errors import ModelUnavailableError
from sift.api.outside_json import MOST_ANSWER_DEPTH, OutsideJsonError, read_outside_json
from sift.api.package import PACKAGE
from sift.api.serving import MachineAddress
from sift.api.wire import read_answer
from sift.domain.codec.codes import MOST_BITS, Floats, Halves
from sift.domain.text.embedding import RECIPE
from sift.domain.text.wording import counted
from sift.inference.prepared import ModelsPrepared
from sift.remote.lines import reason_of
from sift.remote.pinned import (
    KEY_REMEDY,
    REACH_REMEDY,
    WAITS,
    GivenUpError,
    PinnedConnection,
    Resolve,
    Waits,
    WithinDeadline,
    addresses,
)
from sift.remote.pulses import never_silent

MOST_TEXTS = 256
MOST_WORKER_BODY = 32 << 20
HALF_BYTES = 2
MOST_WORKER_ANSWER_BYTES = 2 * MOST_TEXTS * MOST_BITS * HALF_BYTES
INFO = "/"
EMBED = "/embed"
RERANK = "/rerank"
OCR = "/ocr"
BOARD = "/board"
JSON = "application/json"
SHOWN_BYTES = 200
UNAUTHORIZED = 401
ANSWERED = 200
SAME_SIFT = "install the same sift on both, and reach the worker directly"
FAILED_REMEDY = "see the worker's log for what failed"
AGAIN_REMEDY = "ask again: this sift then takes the worker's model as it is now"
MODEL_HEADER = "Sift-Model"
NOTHING_SAID = "nothing a worker says of itself"
CLOSED_BY_THE_WORKER = (ConnectionError, ssl.SSLEOFError)
UNIT_SLACK = 0.01
WIDE_REMEDY = "lend a model whose vectors hold fewer numbers"


def series(release: str) -> tuple[str, ...]:
    parts = tuple(release.split("."))
    return parts[:1] if parts[0] != "0" else parts[:2]


@dataclass(frozen=True, slots=True)
class WorkerSays:
    model: str
    width: int


def _text(value: object) -> str | None:
    return value if isinstance(value, str) and value else None


def _whole(value: object) -> int | None:
    return value if isinstance(value, int) and not isinstance(value, bool) and value > 0 else None


def answer_json(raw: bytes) -> object:
    try:
        return read_outside_json(raw, MOST_ANSWER_DEPTH)
    except OutsideJsonError:
        return None


def _scores(raw: bytes) -> list[float] | None:
    read = answer_json(raw)
    found = cast("dict[str, object]", read).get("scores") if isinstance(read, dict) else None
    if not isinstance(found, list):
        return None
    scores = cast("list[object]", found)
    numbers = [each for each in scores if isinstance(each, int | float) and not isinstance(each, bool)]
    return [float(each) for each in numbers] if len(numbers) == len(scores) else None


class OtherModelError(ModelUnavailableError):
    pass


def unfit(
    worker: MachineAddress, answered: str, kind: type[ModelUnavailableError] = ModelUnavailableError
) -> ModelUnavailableError:
    told = f"worker {worker.address} answered {answered}: not what this sift asked it for"
    return kind(told, SAME_SIFT)


def _same_sift(worker: MachineAddress, release: str, said: dict[str, object]) -> None:
    theirs = said.get("version")
    if not isinstance(theirs, str) or series(theirs) != series(release):
        told = f"worker {worker.address} runs sift {theirs}, this machine sift {release}"
        raise ModelUnavailableError(told, SAME_SIFT)
    if said.get("recipe") != RECIPE:
        told = f"worker {worker.address} makes passages into vectors another way"
        raise ModelUnavailableError(f"{told} (recipe {said.get('recipe')}, here {RECIPE})", SAME_SIFT)


def worker_said(worker: MachineAddress, release: str, raw: bytes) -> dict[str, object]:
    read = answer_json(raw)
    if not isinstance(read, dict):
        raise unfit(worker, NOTHING_SAID)
    said = cast("dict[str, object]", read)
    _same_sift(worker, release, said)
    return said


def _checked(worker: MachineAddress, release: str, raw: bytes) -> WorkerSays:
    said = worker_said(worker, release, raw)
    model, width = _text(said.get("model")), _whole(said.get("width"))
    if model is None:
        raise unfit(worker, "no model")
    if width is None:
        raise unfit(worker, "no length of its vectors")
    if width > MOST_BITS:
        told = f"worker {worker.address} embeds with {model}, whose vectors hold {width:,} numbers"
        raise ModelUnavailableError(f"{told}: sift codes at most {MOST_BITS:,}", WIDE_REMEDY)
    return WorkerSays(model, width)


def _vectors_in(worker: MachineAddress, raw: bytes, texts: int, width: int) -> Halves:
    if len(raw) != texts * width * HALF_BYTES:
        raise unfit(worker, f"{len(raw):,} bytes for {counted(texts, 'text')} of {width:,} numbers each")
    vectors = np.frombuffer(raw, np.float16).reshape(texts, width)
    lengths = np.linalg.norm(vectors.astype(np.float32), axis=1)
    off = lengths[np.isfinite(lengths) & (lengths > 0) & (np.abs(lengths - 1) > UNIT_SLACK)]
    if len(off):
        raise unfit(worker, f"a vector of length {off[0]:.3g}, not 1")
    return vectors


def _scores_in(worker: MachineAddress, raw: bytes, texts: int) -> Floats:
    scores = _scores(raw)
    if scores is None:
        raise unfit(worker, "no list of scores")
    if len(scores) != texts:
        raise unfit(worker, f"{counted(len(scores), 'score')} for {counted(texts, 'text')}")
    return np.array(scores, np.float32)


@dataclass(frozen=True, slots=True)
class WorkerAnswer:
    status: int
    data: bytes
    model: str | None


@dataclass(frozen=True, slots=True)
class Asking:
    method: str
    path: str
    body: bytes | None
    headers: dict[str, str]


def _sent(connection: PinnedConnection, asking: Asking, most_answer: int) -> WorkerAnswer:
    if connection.sock is None:
        connection.connect()
    cast("WithinDeadline", connection.sock).exchanged_within(connection.waits)
    connection.request(asking.method, asking.path, asking.body, asking.headers)
    response = connection.getresponse()
    data = response.read(most_answer + 1)
    if len(data) > most_answer:
        raise unfit(connection.worker, f"more than {most_answer:,} bytes")
    return WorkerAnswer(response.status, data, response.getheader(MODEL_HEADER))


def _other_model(worker: MachineAddress, before: str, now: str | None) -> ModelUnavailableError:
    if now is None:
        return unfit(worker, "vectors without the name of their model", OtherModelError)
    told = f"worker {worker.address} embeds with {unquote(now)} now, not with {before} as before"
    return OtherModelError(told, AGAIN_REMEDY)


def _unreachable(worker: MachineAddress, error: OSError | http.client.HTTPException) -> ModelUnavailableError:
    said = f"worker {worker.address} is unreachable or failed: {reason_of(error)}"
    return ModelUnavailableError(said, REACH_REMEDY)


def failed_answer(worker: MachineAddress, answer: WorkerAnswer) -> str:
    shown = answer.data[:SHOWN_BYTES].decode(errors="replace")
    return f"worker {worker.address} answered {answer.status}: {shown}"


def checked(worker: MachineAddress, answer: WorkerAnswer) -> WorkerAnswer:
    if answer.status != ANSWERED:
        raise ModelUnavailableError(failed_answer(worker, answer), FAILED_REMEDY)
    return answer


def _unheard(worker: MachineAddress, silence: str) -> ModelUnavailableError:
    return ModelUnavailableError(f"worker {worker.address} {silence}", REACH_REMEDY)


@dataclass(slots=True, eq=False, weakref_slot=True)
class WorkerLine:
    worker: MachineAddress
    resolve: Resolve = addresses
    waits: Waits = WAITS
    silence: Callable[[str], str | None] = never_silent
    most_answer: int = MOST_WORKER_ANSWER_BYTES
    lock: threading.Lock = field(default_factory=threading.Lock)
    connection: PinnedConnection | None = None

    def answered(self, path: str, payload: object) -> WorkerAnswer:
        silent = self.silence(self.worker.address)
        if silent is not None:
            raise _unheard(self.worker, silent)
        body = None if payload is None else json.dumps(payload).encode()
        headers = {"Authorization": f"Bearer {self.worker.token}", "Content-Type": JSON}
        with self.lock:
            answer = self._exchanged(Asking("GET" if body is None else "POST", path, body, headers))
        if answer.status == UNAUTHORIZED:
            raise ModelUnavailableError(f"worker {self.worker.address} refused the key", KEY_REMEDY)
        return answer

    def asked(self, path: str, payload: object) -> WorkerAnswer:
        return checked(self.worker, self.answered(path, payload))

    def close(self) -> None:
        with self.lock:
            if self.connection is not None:
                self.connection.close()

    def _exchanged(self, asking: Asking) -> WorkerAnswer:
        connection = self.connection or self._connected()
        again = connection.sock is not None
        while True:
            try:
                return _sent(connection, asking, self.most_answer)
            except ModelUnavailableError:
                connection.close()
                raise
            except GivenUpError as error:
                connection.close()
                raise _unheard(self.worker, str(error)) from None
            except (OSError, http.client.HTTPException) as error:
                connection.close()
                if not (again and isinstance(error, CLOSED_BY_THE_WORKER)):
                    raise _unreachable(self.worker, error) from None
                again = False

    def _connected(self) -> PinnedConnection:
        connection = PinnedConnection(self.worker, self.resolve, self.waits, silence=self.silence)
        weakref.finalize(self, connection.close)
        self.connection = connection
        return connection


def _embedded(line: WorkerLine, said: WorkerSays, part: Sequence[str], *, query: bool) -> Halves:
    answer = line.asked(EMBED, {"texts": list(part), "query": query})
    if answer.model != quote(said.model, safe=""):
        raise _other_model(line.worker, said.model, answer.model)
    return _vectors_in(line.worker, answer.data, len(part), said.width)


@dataclass(slots=True, eq=False)
class Remote:
    worker: MachineAddress
    release: str
    resolve: Resolve = addresses
    said: WorkerSays | None = None
    waits: Waits = WAITS
    silence: Callable[[str], str | None] = never_silent
    line: WorkerLine = field(init=False)

    def __post_init__(self) -> None:
        self.line = WorkerLine(self.worker, self.resolve, self.waits, self.silence)

    @property
    def name(self) -> str:
        return self._said().model

    def prepare(self) -> ModelsPrepared:
        self._said()
        return ModelsPrepared((), built=False)

    def prepare_many(self) -> ModelsPrepared:
        return self.prepare()

    def prepare_ranker(self) -> ModelsPrepared:
        return self.prepare()

    def release_idle(self) -> bool:
        return False

    def close(self) -> None:
        self.line.close()

    def encode(self, texts: Sequence[str], *, query: bool) -> Halves:
        said = self._said()
        try:
            parts = [
                _embedded(self.line, said, part, query=query)
                for part in (texts[at : at + MOST_TEXTS] for at in range(0, len(texts), MOST_TEXTS))
            ]
        except OtherModelError:
            self.said = None
            raise
        return np.concatenate(parts) if parts else np.empty((0, said.width), np.float16)

    def rerank(self, query: str, texts: Sequence[str]) -> Floats:
        parts = [
            _scores_in(self.worker, self.line.asked(RERANK, {"query": query, "texts": list(part)}).data, len(part))
            for part in (texts[at : at + MOST_TEXTS] for at in range(0, len(texts), MOST_TEXTS))
        ]
        return np.concatenate(parts) if parts else np.empty(0, np.float32)

    def _said(self) -> WorkerSays:
        if self.said is None:
            self.said = _checked(self.worker, self.release, self.line.asked(INFO, None).data)
        return self.said


def worker_board(worker: MachineAddress) -> WorkerBoard:
    line = WorkerLine(worker)
    try:
        return read_answer(WorkerBoard, answer_json(line.asked(BOARD, None).data))
    finally:
        line.close()


def remote(worker: MachineAddress, silence: Callable[[str], str | None] = never_silent) -> Remote:
    return Remote(worker, version(PACKAGE), silence=silence)
