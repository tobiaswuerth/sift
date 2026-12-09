import base64
from collections.abc import Sequence
from dataclasses import dataclass, field
from importlib.metadata import version
from typing import cast

from sift.api.package import PACKAGE
from sift.api.serving import WorkerAddress
from sift.inference.remote import INFO, OCR, Resolve, Waits, WorkerLine, addresses, answer_json, unfit, worker_said

OCR_ANSWER_SECONDS = 1800.0
OCR_WAITS = Waits(answer=OCR_ANSWER_SECONDS)


def _ocr_model(worker: WorkerAddress, release: str, raw: bytes) -> str:
    model = worker_said(worker, release, raw).get("ocr")
    if not isinstance(model, str) or not model:
        raise unfit(worker, "no OCR model")
    return model


def _text_in(worker: WorkerAddress, raw: bytes) -> str:
    read = answer_json(raw)
    text = cast("dict[str, object]", read).get("text") if isinstance(read, dict) else None
    if not isinstance(text, str):
        raise unfit(worker, "no text of the page")
    return text


@dataclass(slots=True, eq=False)
class RemoteOcr:
    worker: WorkerAddress
    release: str
    resolve: Resolve = addresses
    waits: Waits = OCR_WAITS
    said: str | None = None
    line: WorkerLine = field(init=False)

    def __post_init__(self) -> None:
        self.line = WorkerLine(self.worker, self.resolve, self.waits)

    @property
    def model(self) -> str:
        if self.said is None:
            self.said = _ocr_model(self.worker, self.release, self.line.asked(INFO, None).data)
        return self.said

    def pages_text(self, pictures: Sequence[bytes]) -> list[str]:
        return [self._page_text(picture) for picture in pictures]

    def close(self) -> None:
        self.line.close()

    def _page_text(self, picture: bytes) -> str:
        sent = {"picture": base64.b64encode(picture).decode()}
        return _text_in(self.worker, self.line.asked(OCR, sent).data)


def remote_ocr(worker: WorkerAddress) -> RemoteOcr:
    return RemoteOcr(worker, version(PACKAGE))
