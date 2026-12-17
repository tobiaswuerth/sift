import base64
from collections.abc import Callable, Sequence
from dataclasses import dataclass, field
from importlib.metadata import version
from typing import cast

from sift.api.package import PACKAGE
from sift.api.serving import MachineAddress
from sift.domain.text.decoding import encodable
from sift.inference.loading import PageFailedError
from sift.inference.remote import (
    FAILED_REMEDY,
    INFO,
    MOST_WORKER_BODY,
    OCR,
    WorkerLine,
    answer_json,
    checked,
    failed_answer,
    unfit,
    worker_said,
)
from sift.remote.pinned import WAITS, Resolve, Waits, addresses
from sift.remote.pulses import never_silent

OCR_ANSWER_SECONDS = 1800.0
OCR_WAITS = Waits(answer=OCR_ANSWER_SECONDS)
ONE_PAGE = frozenset({400, 500})
ONE, MANY = "picture", "pictures"
PAGES_SAID = "ocr_pages"
EMPTY_REQUEST = 16
APART = 2
QUOTES = 2


@dataclass(frozen=True, slots=True)
class WorkerReads:
    model: str
    pages: int | None


def _reads(worker: MachineAddress, release: str, raw: bytes) -> WorkerReads:
    said = worker_said(worker, release, raw)
    model = said.get("ocr")
    if not isinstance(model, str) or not model:
        raise unfit(worker, "no OCR model")
    if PAGES_SAID not in said:
        return WorkerReads(model, None)
    pages = said[PAGES_SAID]
    if isinstance(pages, bool) or not isinstance(pages, int) or pages < 1:
        raise unfit(worker, "no count of the pages it reads at once")
    return WorkerReads(model, pages)


def _text_in(worker: MachineAddress, raw: bytes) -> str:
    read = answer_json(raw)
    text = cast("dict[str, object]", read).get("text") if isinstance(read, dict) else None
    if not isinstance(text, str) or not encodable(text):
        raise unfit(worker, "no text of the page")
    return text


def _texts_in(worker: MachineAddress, raw: bytes, count: int) -> list[str]:
    read = answer_json(raw)
    texts = cast("dict[str, object]", read).get("texts") if isinstance(read, dict) else None
    listed = cast("list[object]", texts) if isinstance(texts, list) else []
    found = [text for text in listed if isinstance(text, str) and encodable(text)]
    if len(found) != count or len(listed) != count:
        raise unfit(worker, "no text of each page")
    return found


def requests_of(pictures: Sequence[str], most_pages: int, most_bytes: int) -> list[list[str]]:
    requests: list[list[str]] = []
    size = 0
    for picture in pictures:
        grown = size + APART + QUOTES + len(picture)
        if not requests or len(requests[-1]) == most_pages or grown > most_bytes:
            requests.append([])
            grown = EMPTY_REQUEST + QUOTES + len(picture)
        requests[-1].append(picture)
        size = grown
    return requests


@dataclass(slots=True, eq=False)
class RemoteOcr:
    worker: MachineAddress
    release: str
    resolve: Resolve = addresses
    waits: Waits = OCR_WAITS
    info_waits: Waits = WAITS
    most_body: int = MOST_WORKER_BODY
    silence: Callable[[str], str | None] = never_silent
    said: WorkerReads | None = None
    line: WorkerLine = field(init=False)

    def __post_init__(self) -> None:
        self.line = WorkerLine(self.worker, self.resolve, self.waits, self.silence)

    @property
    def model(self) -> str:
        return self._reads().model

    @property
    def pages_at_once(self) -> int:
        return self._reads().pages or 1

    def pages_text(self, pictures: Sequence[bytes]) -> list[str]:
        most = self._reads().pages
        encoded = [base64.b64encode(picture).decode() for picture in pictures]
        if most is None:
            return [_text_in(self.worker, self._answer({ONE: picture})) for picture in encoded]
        sent = requests_of(encoded, most, self.most_body)
        return [text for each in sent for text in _texts_in(self.worker, self._answer({MANY: each}), len(each))]

    def close(self) -> None:
        self.line.close()

    def _reads(self) -> WorkerReads:
        if self.said is None:
            asking = WorkerLine(self.worker, self.resolve, self.info_waits, self.silence)
            try:
                self.said = _reads(self.worker, self.release, asking.asked(INFO, None).data)
            finally:
                asking.close()
        return self.said

    def _answer(self, sent: dict[str, object]) -> bytes:
        answer = self.line.answered(OCR, sent)
        if answer.status in ONE_PAGE:
            raise PageFailedError(failed_answer(self.worker, answer), FAILED_REMEDY)
        return checked(self.worker, answer).data


def remote_ocr(worker: MachineAddress, silence: Callable[[str], str | None] = never_silent) -> RemoteOcr:
    return RemoteOcr(worker, version(PACKAGE), silence=silence)
