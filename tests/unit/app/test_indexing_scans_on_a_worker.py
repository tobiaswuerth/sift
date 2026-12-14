from pathlib import Path

import pytest

from sift.api.events import Event
from sift.app.scans import CPU_READING, FAILED, OFF, UNREACHED, Scanning
from sift.domain.text.scans import OcrSetting
from sift.inference.loading import OcrModule
from tests.homes import unreadable_files
from tests.later import pictured_here
from tests.ocr import WORKER_OCR, FakeReader
from tests.scans import READ, indexed, notes, scan, text_of

AWAY = "worker https://workstation:8766 is unreachable or failed: timed out"
FAILING = "worker https://workstation:8766 answered 503: too little of the GPU's memory is free now"
REFUSED = "worker https://workstation:8766 answered 500: Internal Server Error"


@pytest.fixture
def home(tmp_path: Path) -> Path:
    return tmp_path / "home"


def no_ocr_here() -> OcrModule:
    pytest.fail("OCR was loaded on this machine though a worker is set")


def on_a_worker(reader: FakeReader, setting: OcrSetting = OcrSetting.ON) -> Scanning:
    return Scanning(setting, no_ocr_here, pictured_here, worker=lambda: reader)


@pytest.mark.parametrize("at_once, read", [(32, [3]), (1, [2])])
def test_a_worker_reading_one_page_at_a_time_reads_fewer_first_pages_of_a_scan(
    home: Path, scans: Path, at_once: int, read: list[int]
) -> None:
    (scans / "scan.pdf").write_bytes(scan(pages=3))
    reader = FakeReader(at_once=at_once)
    indexed(home, Scanning(worker=lambda: reader, pictures=pictured_here, most_slow_pages=2))
    assert reader.read == read


@pytest.mark.usefixtures("scans")
def test_scans_are_read_on_the_worker_when_one_is_set_naming_its_model_and_never_here(home: Path) -> None:
    reader, said = FakeReader(), list[Event]()
    assert indexed(home, on_a_worker(reader), said).unreadable == 0
    assert (text_of(home, "scans/scan.pdf"), reader.read, reader.closed) == ((*READ[:2], WORKER_OCR), [2], 1)
    assert "scan.pdf: a scan, read with OCR (2 pages)" in notes(said)
    assert CPU_READING not in notes(said)


def test_a_worker_out_of_reach_leaves_its_scans_for_the_next_index_and_reads_none_here(home: Path, scans: Path) -> None:
    (scans / "second.pdf").write_bytes(scan())
    away = FakeReader(unreachable=AWAY)
    assert indexed(home, on_a_worker(away)).unreadable == 2
    assert [each.problem for each in unreadable_files(home)] == [UNREACHED.format(AWAY)] * 2
    assert away.closed == 1
    assert UNREACHED == "a scan, and the worker could not be asked to read it ({}); the next index tries again"
    back = FakeReader()
    assert indexed(home, on_a_worker(back)).unreadable == 0
    assert sorted(back.read) == [1, 2]


def test_a_worker_that_fails_on_a_scan_is_asked_no_more_that_index_and_its_scans_are_left_for_the_next(
    home: Path, scans: Path
) -> None:
    (scans / "second.pdf").write_bytes(scan())
    failing = FakeReader(failing=FAILING)
    assert indexed(home, on_a_worker(failing)).unreadable == 2
    assert [(each.path, each.problem) for each in unreadable_files(home)] == [
        ("scan.pdf", FAILED.format(FAILING)),
        ("second.pdf", UNREACHED.format(FAILING)),
    ]
    assert (failing.asked, failing.closed) == (1, 1)
    assert indexed(home, on_a_worker(FakeReader())).unreadable == 0
    assert text_of(home, "scans/scan.pdf") == (*READ[:2], WORKER_OCR)


def test_a_page_the_worker_fails_on_leaves_its_scan_alone_for_the_next_index_and_the_others_are_read(
    home: Path, scans: Path
) -> None:
    (scans / "second.pdf").write_bytes(scan())
    reader = FakeReader(page_failing=REFUSED)
    assert indexed(home, on_a_worker(reader)).unreadable == 1
    assert [(each.path, each.problem) for each in unreadable_files(home)] == [("scan.pdf", FAILED.format(REFUSED))]
    assert (reader.asked, reader.read, reader.closed) == (2, [1], 1)


def no_worker() -> FakeReader:
    pytest.fail("a worker was asked though OCR is off")


@pytest.mark.usefixtures("scans")
def test_ocr_switched_off_asks_no_worker(home: Path) -> None:
    assert indexed(home, Scanning(OcrSetting.OFF, no_ocr_here, pictured_here, worker=no_worker)).unreadable == 1
    assert [each.problem for each in unreadable_files(home)] == [OFF]
