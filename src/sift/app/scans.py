from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, replace
from enum import Enum
from functools import partial
from pathlib import Path

from sift.api.errors import ModelUnavailableError
from sift.api.events import Noted, Reporter
from sift.domain.text.documents import FileRead, Refused, Scan
from sift.domain.text.notes import Document
from sift.domain.text.scans import MOST_PAGES, MOST_SLOW_PAGES, PAGES_AT_ONCE, OcrSetting, read_scan
from sift.inference.hub import OCR_MODEL
from sift.inference.loading import OcrModule, PageFailedError, PageReader, ocr_module
from sift.ingest.pictured import Pages, ToPicture
from sift.ingest.sandbox import OpenPicturing, Picturing, answered, picturing
from sift.ingest.tables import markdown_tables

OFF = "a scan; SIFT_OCR is off"
BUSY = "a scan; too little of the GPU's memory is free now; the next index tries again"
NOT_LOADED = "a scan, and its OCR model could not be loaded ({}); the next index tries again"
FAILED = "a scan, and OCR failed ({}); the next index tries again"
UNREACHED = "a scan, and the worker could not be asked to read it ({}); the next index tries again"
UNPICTURED = "a scan whose pages could not be pictured: {}"
NO_TEXT_FOUND = "a scan, and OCR found no text in it"
CPU_READING = "scans are read on the CPU, which takes minutes a page; SIFT_OCR=off skips them"
ON_THE_CPU = "cpu"


@dataclass(frozen=True, slots=True)
class Scanning:
    setting: OcrSetting = OcrSetting.ON
    module: Callable[[], OcrModule] = ocr_module
    pictures: OpenPicturing = picturing
    most_pages: int = MOST_PAGES
    gpus: str | None = None
    worker: Callable[[], PageReader] | None = None
    most_slow_pages: int = MOST_SLOW_PAGES
    pages_at_once: int = PAGES_AT_ONCE

    def most_for(self, *, slow: bool) -> int:
        return min(self.most_pages, self.most_slow_pages) if slow else self.most_pages


SCANNING = Scanning()


class ScanAgain(Enum):
    NEVER = "once the file changes"
    NEXT_INDEX = "at the next index"
    PASSING = "once the GPU has room, within this index too"
    SETTING = "once SIFT_OCR is on"


@dataclass(frozen=True, slots=True)
class ScanUnread:
    problem: str
    again: ScanAgain


@dataclass(frozen=True, slots=True)
class _Reader:
    model: str
    read: Callable[[Sequence[bytes]], list[str]]
    release: Callable[[], None]
    most_pages: int
    note: str | None = None
    fails_for_the_index: bool = False


def _on_the_worker(scanning: Scanning, made: Callable[[], PageReader]) -> _Reader | ScanUnread:
    reader = made()
    try:
        model, at_once = reader.model, reader.pages_at_once
    except ModelUnavailableError as error:
        reader.close()
        return ScanUnread(UNREACHED.format(error.message), ScanAgain.NEXT_INDEX)
    most = scanning.most_for(slow=at_once == 1)
    return _Reader(model, reader.pages_text, reader.close, most, fails_for_the_index=True)


def _here(scanning: Scanning) -> _Reader | ScanUnread:
    module = scanning.module()
    device = module.ocr_device(scanning.gpus)
    if device.busy:
        return ScanUnread(BUSY, ScanAgain.PASSING)
    try:
        ocr = module.loaded_ocr(device)
    except ModelUnavailableError as error:
        return ScanUnread(NOT_LOADED.format(error.message), ScanAgain.NEXT_INDEX)
    slow = device.name == ON_THE_CPU
    most = scanning.most_for(slow=slow)
    note = CPU_READING if slow else None
    return _Reader(OCR_MODEL, partial(module.pages_text, ocr), partial(module.let_go, device), most, note)


def _available(scanning: Scanning) -> _Reader | ScanUnread:
    if scanning.setting is OcrSetting.OFF:
        return ScanUnread(OFF, ScanAgain.SETTING)
    if scanning.worker is not None:
        return _on_the_worker(scanning, scanning.worker)
    return _here(scanning)


@dataclass(slots=True)
class ScanModel:
    scanning: Scanning
    held: _Reader | ScanUnread | None = None

    def reader(self) -> _Reader | ScanUnread:
        if self.held is None or (isinstance(self.held, ScanUnread) and self.held.again is ScanAgain.PASSING):
            self.held = _available(self.scanning)
        return self.held

    def loaded(self) -> bool:
        return isinstance(self.held, _Reader)

    def given_up(self, unread: ScanUnread) -> None:
        self.let_go()
        self.held = unread

    def let_go(self) -> None:
        held, self.held = self.held, None
        if isinstance(held, _Reader):
            release = held.release
            del held
            release()


@dataclass(frozen=True, slots=True)
class ScanRun:
    model: ScanModel
    picturing: Picturing
    report: Reporter


@dataclass(frozen=True, slots=True)
class ScansRead:
    read: FileRead
    model_ready: bool


def _pages_said(read: int, count: int) -> str:
    return f"{read} page{'' if read == 1 else 's'}" if read == count else f"its first {read} of {count} pages"


def _named(path: str, key: str) -> str:
    return f"{path}#{key}" if key else path


def _pictured(run: ScanRun, path: str, scan: Scan, first: int, most: int) -> Pages | ScanUnread:
    asked = ToPicture(Path(path), len(scan.raw), scan.raw, first, most)
    ((_, found),) = list(answered(run.picturing([asked])))
    match found:
        case Pages():
            return found
        case Refused(problem=problem):
            return ScanUnread(UNPICTURED.format(problem), ScanAgain.NEVER)
        case unpictured:
            return ScanUnread(UNPICTURED.format(unpictured.problem), ScanAgain.NEVER)


def _pages_read(run: ScanRun, reader: _Reader, path: str, scan: Scan) -> tuple[list[str], int] | ScanUnread:
    texts, count, at_once = list[str](), 0, run.model.scanning.pages_at_once
    for first in range(0, reader.most_pages, at_once):
        pictured = _pictured(run, path, scan, first, min(at_once, reader.most_pages - first))
        if isinstance(pictured, ScanUnread):
            return pictured
        texts += reader.read(pictured.pictures)
        count = pictured.count
        if first + at_once >= count:
            break
    return texts, count


def _scan_read(run: ScanRun, path: str, scan: Scan) -> Document | ScanUnread:
    reader = run.model.reader()
    if isinstance(reader, ScanUnread):
        return reader
    if reader.note is not None:
        run.report(Noted(reader.note))
        run.model.held = replace(reader, note=None)
    try:
        read = _pages_read(run, reader, path, scan)
    except ModelUnavailableError as error:
        if reader.fails_for_the_index and not isinstance(error, PageFailedError):
            run.model.given_up(ScanUnread(UNREACHED.format(error.message), ScanAgain.NEXT_INDEX))
        return ScanUnread(FAILED.format(error.message), ScanAgain.NEXT_INDEX)
    if isinstance(read, ScanUnread):
        return read
    texts, count = read
    found = read_scan(scan.document, [markdown_tables(text) for text in texts], reader.model)
    if found is None:
        return ScanUnread(NO_TEXT_FOUND, ScanAgain.NEVER)
    run.report(Noted(f"{_named(path, scan.document.key)}: a scan, read with OCR ({_pages_said(len(texts), count)})"))
    return found


def scans_read(run: ScanRun, path: str, read: FileRead, held: Mapping[str, str]) -> ScansRead:
    documents, problems, again = list(read.documents), list(read.problems), read.read_again
    skipped = tried = False
    for scan in read.scans:
        key = scan.document.key
        if held.get(key) == scan.document.digest:
            documents.append(scan.document)
            continue
        tried = True
        match _scan_read(run, path, scan):
            case ScanUnread() as unread:
                problems.append(f"{key}: {unread.problem}" if key else unread.problem)
                again |= unread.again in {ScanAgain.NEXT_INDEX, ScanAgain.PASSING}
                skipped |= unread.again is ScanAgain.SETTING
            case found:
                documents.append(found)
    under = run.model.scanning.setting if skipped else None
    return ScansRead(FileRead(tuple(documents), tuple(problems), (), again, under), tried and run.model.loaded())
