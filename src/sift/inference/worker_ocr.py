import base64
from collections.abc import Sequence
from dataclasses import dataclass, field
from importlib.metadata import version
from typing import cast

from sift.api.package import PACKAGE
from sift.api.serving import MachineAddress
from sift.domain.text.decoding import encodable
from sift.inference.loading import PageFailedError
from sift.inference.pinned import WAITS, Resolve, Waits, addresses
from sift.inference.remote import (
    FAILED_REMEDY,
    INFO,
    OCR,
    WorkerLine,
    answer_json,
    checked,
    failed_answer,
    unfit,
    worker_said,
)

OCR_ANSWER_SECONDS = 1800.0
OCR_WAITS = Waits(answer=OCR_ANSWER_SECONDS)
ONE_PAGE = frozenset({400, 500})


def _ocr_model(worker: MachineAddress, release: str, raw: bytes) -> str:
    model = worker_said(worker, release, raw).get("ocr")
    if not isinstance(model, str) or not model:
        raise unfit(worker, "no OCR model")
    return model


def _text_in(worker: MachineAddress, raw: bytes) -> str:
    read = answer_json(raw)
    text = cast("dict[str, object]", read).get("text") if isinstance(read, dict) else None
    if not isinstance(text, str) or not encodable(text):
        raise unfit(worker, "no text of the page")
    return text


@dataclass(slots=True, eq=False)
class RemoteOcr:
    worker: MachineAddress
    release: str
    resolve: Resolve = addresses
    waits: Waits = OCR_WAITS
    info_waits: Waits = WAITS
    said: str | None = None
    line: WorkerLine = field(init=False)

    def __post_init__(self) -> None:
        self.line = WorkerLine(self.worker, self.resolve, self.waits)

    @property
    def model(self) -> str:
        if self.said is None:
            asking = WorkerLine(self.worker, self.resolve, self.info_waits)
            try:
                self.said = _ocr_model(self.worker, self.release, asking.asked(INFO, None).data)
            finally:
                asking.close()
        return self.said

    def pages_text(self, pictures: Sequence[bytes]) -> list[str]:
        return [self._page_text(picture) for picture in pictures]

    def close(self) -> None:
        self.line.close()

    def _page_text(self, picture: bytes) -> str:
        sent = {"picture": base64.b64encode(picture).decode()}
        answer = self.line.answered(OCR, sent)
        if answer.status in ONE_PAGE:
            raise PageFailedError(failed_answer(self.worker, answer), FAILED_REMEDY)
        return _text_in(self.worker, checked(self.worker, answer).data)


def remote_ocr(worker: MachineAddress) -> RemoteOcr:
    return RemoteOcr(worker, version(PACKAGE))
