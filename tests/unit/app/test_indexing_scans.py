import contextlib
import sqlite3
from collections.abc import Callable, Generator, Iterable, Iterator
from contextlib import contextmanager
from pathlib import Path

import pytest
import torch

from sift.api.collections import AddCollection
from sift.api.events import Advanced, Event, Noted, Phase, PhaseStarted
from sift.api.indexing import FileIndexed, IndexCollections, Indexed
from sift.app.collections import add
from sift.app.filing import Readers
from sift.app.indexing import index
from sift.app.scans import BUSY, CPU_READING, FAILED, NO_TEXT_FOUND, NOT_LOADED, OFF, Scanning
from sift.domain.text.documents import Again, Outcome, Refused
from sift.domain.text.scans import MOST_PAGES, MOST_SLOW_PAGES, PAGES_AT_ONCE, OcrSetting
from sift.inference.accelerator import CPU, HIDDEN, Device
from sift.inference.hub import OCR_MODEL
from sift.ingest.pages import pages
from sift.ingest.pictured import Pages, Pictured, ToPicture, Unpictured
from sift.ingest.readers import ToRead, read_file
from sift.ingest.sandbox import ENDED, FileReading, OpenReading, Picturing
from sift.storage.catalog import known_collections
from tests.files import write
from tests.homes import unreadable_files
from tests.later import later, pictured_here, reading
from tests.mails import mail_bytes, message
from tests.ocr import GIB_FULL, GPU, UNLOADED, FakeOcr
from tests.scans import READ, Converting, indexed, notes, scan, scan_sized, scanning, text_of

BUSY_GPU = Device("cpu", torch.float32, busy=True)
HIDDEN_GPU = Device("cpu", torch.float32, notice=HIDDEN.format("-1"))


@pytest.fixture
def home(tmp_path: Path) -> Path:
    return tmp_path / "home"


@pytest.mark.usefixtures("scans")
def test_a_scan_is_read_by_ocr_when_indexed_saying_so(home: Path) -> None:
    ocr, said = FakeOcr(), list[Event]()
    assert indexed(home, scanning(ocr), said) == Indexed(files=2, added=2, changed=0, removed=0, unreadable=0)
    assert (text_of(home, "scans/scan.pdf"), ocr.read) == (READ, [2])
    assert "scan.pdf: a scan, read with OCR (2 pages)" in notes(said)
    assert CPU_READING not in notes(said)
    assert ocr.let_go_of == [GPU]


def _backwards(converting: Converting) -> OpenReading:
    @contextmanager
    def opened() -> Generator[FileReading]:
        def read(asked: Iterable[ToRead]) -> Iterator[tuple[int, Outcome]]:
            return reversed([(at, read_file(each, converting=converting)) for at, each in enumerate(asked)])

        yield read

    return opened


def test_scans_are_read_in_the_order_of_their_paths_whatever_order_the_readers_answer_in(
    tmp_path: Path, home: Path
) -> None:
    root = tmp_path / "scans"
    root.mkdir()
    for name in "abc":
        (root / f"{name}.pdf").write_bytes(scan())
    add(home, AddCollection(str(root)))
    said: list[Event] = []
    readers = Readers(clock=later, files=_backwards(Converting()), scanning=scanning(FakeOcr()))
    _ = index(home, IndexCollections(), said.append, readers=readers)
    assert notes(said) == [f"{name}.pdf: a scan, read with OCR (1 page)" for name in "abc"]


def test_ocr_never_loaded_by_an_index_has_nothing_to_let_go(home: Path, tmp_path: Path) -> None:
    write(tmp_path / "plain" / "note.md", "# Note\n\nwords\n")
    add(home, AddCollection(str(tmp_path / "plain")))
    ocr = FakeOcr()
    indexed(home, scanning(ocr))
    assert (ocr.loads, ocr.let_go_of) == (0, [])


def test_a_scan_is_read_once_though_its_file_is_read_again(home: Path, scans: Path) -> None:
    ocr = FakeOcr()
    indexed(home, scanning(ocr))
    (scans / "scan.pdf").write_bytes((scans / "scan.pdf").read_bytes())
    converting = Converting()
    assert indexed(home, scanning(ocr), converting=converting).unreadable == 0
    assert (converting.names, ocr.read, text_of(home, "scans/scan.pdf")) == (["scan.pdf"], [2], READ)


def test_a_scan_attached_to_a_mail_is_read_too(tmp_path: Path, home: Path) -> None:
    attached = [("delivery.pdf", scan(), "application/pdf")]
    write(tmp_path / "post" / "offer.eml", "")
    (tmp_path / "post" / "offer.eml").write_bytes(mail_bytes(message(attachments=attached)))
    add(home, AddCollection(str(tmp_path / "post")))
    said: list[Event] = []
    indexed(home, scanning(FakeOcr(words=lambda _: "# Lieferschein")), said)
    assert text_of(home, "post/offer.eml#delivery.pdf") == ("Lieferschein", "# Lieferschein", OCR_MODEL)
    assert "offer.eml#delivery.pdf: a scan, read with OCR (1 page)" in notes(said)


@pytest.mark.parametrize("count, read", [(5, [2, 2, 1]), (4, [2, 2])])
def test_a_long_scan_is_pictured_and_read_a_few_pages_at_a_time_each_page_once_and_in_order(
    home: Path, scans: Path, count: int, read: list[int]
) -> None:
    raw = scan_sized([(300, 200), (200, 300), (400, 100), (100, 400), (250, 250)][:count])
    (scans / "scan.pdf").write_bytes(raw)
    ocr, said = FakeOcr(), list[Event]()
    indexed(home, scanning(ocr, at_once=2), said)
    whole = pages(raw)
    assert isinstance(whole, Pages)
    assert (ocr.read, ocr.seen) == (read, list(whole.pictures))
    assert f"scan.pdf: a scan, read with OCR ({count} pages)" in notes(said)


def test_a_scan_longer_than_its_first_pages_is_read_a_few_at_a_time_up_to_them(home: Path, scans: Path) -> None:
    (scans / "scan.pdf").write_bytes(scan_sized([(100, 140)] * 7))
    ocr, said = FakeOcr(), list[Event]()
    indexed(home, scanning(ocr, pages=5, at_once=2), said)
    assert (ocr.read, "scan.pdf: a scan, read with OCR (its first 5 of 7 pages)" in notes(said)) == ([2, 2, 1], True)


def test_a_scan_read_on_the_cpu_is_read_up_to_fewer_first_pages_than_on_a_gpu(home: Path, scans: Path) -> None:
    (scans / "scan.pdf").write_bytes(scan(pages=3))
    ocr, said = FakeOcr(CPU), list[Event]()
    indexed(home, scanning(ocr, pages=3, slow_pages=2), said)
    assert (ocr.read, "scan.pdf: a scan, read with OCR (its first 2 of 3 pages)" in notes(said)) == ([2], True)
    assert (MOST_PAGES, MOST_SLOW_PAGES, PAGES_AT_ONCE) == (500, 50, 32)


@pytest.mark.usefixtures("scans")
def test_a_scan_s_tables_are_stored_as_markdown_tables(home: Path) -> None:
    table = "<table><tr><th>Item</th><th>2025</th></tr><tr><td>Staff</td><td>455</td></tr></table>"
    indexed(home, scanning(FakeOcr(words=lambda at: f"# Costs {at + 1}\n\n{table}")))
    found = text_of(home, "scans/scan.pdf")
    assert found is not None
    assert found[1].endswith("# Costs 2\n\n| Item | 2025 |\n| --- | --- |\n| Staff | 455 |")


def test_a_long_scan_is_read_up_to_its_first_pages_saying_so(home: Path, scans: Path) -> None:
    (scans / "scan.pdf").write_bytes(scan(pages=3))
    ocr, said = FakeOcr(), list[Event]()
    indexed(home, scanning(ocr, pages=2), said)
    assert (ocr.read, "scan.pdf: a scan, read with OCR (its first 2 of 3 pages)" in notes(said)) == ([2], True)


@pytest.mark.usefixtures("scans")
def test_ocr_is_placed_with_the_gpus_cuda_may_use(home: Path) -> None:
    ocr = FakeOcr()
    indexed(home, Scanning(OcrSetting.ON, lambda: ocr, pictured_here, gpus="1"))
    assert ocr.hidden == ["1"]


@pytest.mark.usefixtures("scans")
def test_scans_are_read_outside_any_write(home: Path) -> None:
    (one,) = known_collections(home)
    ocr = FakeOcr(stores=[one.store])
    indexed(home, scanning(ocr))
    assert ocr.read == [2]


@pytest.mark.parametrize(
    "ocr, problem, again",
    [
        (scanning(FakeOcr(), OcrSetting.OFF), OFF, False),
        (scanning(FakeOcr(BUSY_GPU)), BUSY, True),
        (scanning(FakeOcr(full=True)), FAILED.format(GIB_FULL), True),
        (scanning(FakeOcr(unloadable=True)), NOT_LOADED.format(UNLOADED), True),
        (scanning(FakeOcr(words=lambda _: " ")), NO_TEXT_FOUND, False),
    ],
)
@pytest.mark.usefixtures("scans")
def test_a_scan_that_cannot_be_read_is_left_out_said_and_read_again_only_if_another_try_may_read_it(
    home: Path, ocr: Scanning, problem: str, *, again: bool
) -> None:
    assert indexed(home, ocr).unreadable == 1
    assert (text_of(home, "scans/scan.pdf"), [(each.path, each.problem) for each in unreadable_files(home)]) == (
        None,
        [("scan.pdf", problem)],
    )
    converting = Converting()
    indexed(home, ocr, converting=converting)
    assert converting.names == ["scan.pdf"] * again


@pytest.mark.usefixtures("scans")
def test_a_scan_the_gpu_had_no_room_for_is_read_by_the_next_index_once_it_has(home: Path) -> None:
    assert indexed(home, scanning(FakeOcr(BUSY_GPU))).unreadable == 1
    assert indexed(home, scanning(FakeOcr())).unreadable == 0
    assert text_of(home, "scans/scan.pdf") == READ


@pytest.mark.parametrize("device", [GPU, CPU])
@pytest.mark.usefixtures("scans")
def test_scans_skipped_while_ocr_was_off_are_read_once_it_is_on(home: Path, device: Device) -> None:
    skipping = FakeOcr(CPU)
    assert [indexed(home, scanning(skipping, OcrSetting.OFF)).unreadable for _ in range(2)] == [1, 1]
    reading_ocr, converting = FakeOcr(device), Converting()
    assert indexed(home, scanning(reading_ocr), converting=converting).unreadable == 0
    assert indexed(home, scanning(reading_ocr), converting=converting).unreadable == 0
    assert (skipping.read, reading_ocr.read, converting.names) == ([], [2], ["scan.pdf"])
    assert text_of(home, "scans/scan.pdf") == READ


def named_scan(home: Path, ocr: Scanning, said: list[Event]) -> FileIndexed:
    readers = Readers(clock=later, files=reading(converting=Converting()), scanning=ocr)
    ((file,),) = (
        one.named
        for one in index(home, IndexCollections(files=("scans/scan.pdf",)), said.append, readers=readers).collections
    )
    return file


@pytest.mark.usefixtures("scans")
def test_a_scan_named_is_read_by_ocr_saying_so(home: Path) -> None:
    said = list[Event]()
    assert named_scan(home, scanning(FakeOcr()), said) == FileIndexed("scans/scan.pdf", "added")
    assert text_of(home, "scans/scan.pdf") == READ
    assert "scan.pdf: a scan, read with OCR (2 pages)" in notes(said)


@pytest.mark.usefixtures("scans")
def test_a_scan_named_while_ocr_is_off_is_read_by_the_index_once_it_is_on(home: Path) -> None:
    unread = FileIndexed("scans/scan.pdf", "unreadable", OFF)
    assert named_scan(home, scanning(FakeOcr(), OcrSetting.OFF), []) == unread
    assert indexed(home, scanning(FakeOcr())).unreadable == 0
    assert text_of(home, "scans/scan.pdf") == READ


@pytest.mark.usefixtures("scans")
@pytest.mark.parametrize("device", [CPU, HIDDEN_GPU])
def test_scans_are_read_on_the_cpu_where_no_gpu_can_be_used_saying_so_once_an_index(
    home: Path, scans: Path, device: Device
) -> None:
    (scans / "second.pdf").write_bytes(scan())
    ocr, said = FakeOcr(device), list[Event]()
    assert indexed(home, scanning(ocr), said).unreadable == 0
    assert (sorted(ocr.read), notes(said).count(CPU_READING)) == ([1, 2], 1)
    assert CPU_READING == "scans are read on the CPU, which takes minutes a page; SIFT_OCR=off skips them"


def test_the_model_loads_once_however_many_scans_an_index_reads(home: Path, scans: Path) -> None:
    (scans / "second.pdf").write_bytes(scan())
    ocr = FakeOcr()
    assert indexed(home, scanning(ocr)).unreadable == 0
    assert (ocr.loads, sorted(ocr.read)) == (1, [1, 2])


def test_a_gpu_too_full_at_one_scan_is_asked_again_at_the_next(home: Path, scans: Path) -> None:
    (scans / "second.pdf").write_bytes(scan())
    ocr = FakeOcr(BUSY_GPU, then=GPU)
    assert indexed(home, scanning(ocr)).unreadable == 1
    assert ([(each.path, each.problem) for each in unreadable_files(home)], ocr.read) == ([("scan.pdf", BUSY)], [1])
    assert indexed(home, scanning(ocr)).unreadable == 0
    assert (ocr.loads, ocr.read) == (2, [1, 2])


@pytest.mark.usefixtures("scans")
def test_the_model_loads_once_an_index_however_many_collections_hold_scans(tmp_path: Path, home: Path) -> None:
    more = tmp_path / "more"
    more.mkdir()
    (more / "scan.pdf").write_bytes(scan())
    add(home, AddCollection(str(more)))
    ocr = FakeOcr()
    readers = Readers(clock=later, files=reading(converting=Converting()), scanning=scanning(ocr))
    found = index(home, IndexCollections(), list[Event]().append, readers=readers).collections
    assert [each.outcome for each in found] == [
        Indexed(files=1, added=1, changed=0, removed=0, unreadable=0),
        Indexed(files=2, added=2, changed=0, removed=0, unreadable=0),
    ]
    assert (ocr.loads, ocr.devices, ocr.read) == (1, 1, [1, 2])


def test_a_scan_read_is_kept_though_the_index_stops_while_reading_the_next(home: Path, scans: Path) -> None:
    (scans / "second.pdf").write_bytes(scan())
    ocr = FakeOcr(interrupted_at=1)
    with pytest.raises(KeyboardInterrupt):
        indexed(home, scanning(ocr))
    assert (text_of(home, "scans/scan.pdf"), text_of(home, "scans/second.pdf")) == (READ, None)
    assert text_of(home, "scans/note.md") is not None
    again = FakeOcr()
    assert indexed(home, scanning(again)) == Indexed(files=3, added=1, changed=0, removed=0, unreadable=0)
    assert again.read == [1]


@pytest.mark.parametrize("setting", [OcrSetting.ON, OcrSetting.OFF])
def test_a_scan_counts_as_read_once_its_text_or_problem_is_stored(
    tmp_path: Path, home: Path, setting: OcrSetting
) -> None:
    alone = tmp_path / "alone"
    alone.mkdir()
    (alone / "scan.pdf").write_bytes(scan(pages=2))
    add(home, AddCollection(str(alone)))
    stored: list[bool] = []
    reading_files = [False]

    def seen(event: Event) -> None:
        match event:
            case PhaseStarted(phase=phase):
                reading_files[0] = phase is Phase.READ
            case Advanced() if reading_files[0]:
                stored.append(text_of(home, "alone/scan.pdf") == READ or bool(unreadable_files(home)))
            case _:
                pass

    readers = Readers(clock=later, files=reading(converting=Converting()), scanning=scanning(FakeOcr(), setting))
    index(home, IndexCollections(), seen, readers=readers)
    assert stored == [True]


@pytest.mark.usefixtures("scans")
def test_a_scan_skipped_by_an_index_stopped_after_its_write_is_read_once_ocr_is_on(home: Path) -> None:
    def stopped(event: Event) -> None:
        if isinstance(event, Noted) and event.text == f"scan.pdf: {OFF}":
            raise KeyboardInterrupt

    readers = Readers(clock=later, files=reading(converting=Converting()), scanning=scanning(FakeOcr(), OcrSetting.OFF))
    with pytest.raises(KeyboardInterrupt):
        index(home, IndexCollections(), stopped, readers=readers)
    assert [each.problem for each in unreadable_files(home)] == [OFF]
    assert indexed(home, scanning(FakeOcr())).unreadable == 0
    assert text_of(home, "scans/scan.pdf") == READ


def test_only_files_whose_scans_were_skipped_are_read_once_ocr_is_on(home: Path, scans: Path) -> None:
    (scans / "contract.docx").write_bytes(b"not a document")
    assert indexed(home, scanning(FakeOcr(), OcrSetting.OFF), converting=Converting(failing=("contract.docx",)))
    assert [each.path for each in unreadable_files(home)] == ["contract.docx", "scan.pdf"]
    converting = Converting(failing=("contract.docx",))
    assert indexed(home, scanning(FakeOcr()), converting=converting).unreadable == 1
    assert converting.names == ["scan.pdf"]


def _painted(found: Pictured | Refused) -> Callable[[], contextlib.AbstractContextManager[Picturing]]:
    def answered(asked: Iterable[ToPicture]) -> Iterator[tuple[int, Pictured | Refused]]:
        return ((0, found) for _ in asked)

    @contextmanager
    def opened() -> Generator[Picturing]:
        yield answered

    return opened


@pytest.mark.parametrize("found", [Unpictured("Failed to load document"), Refused(ENDED, Again.NEVER)])
@pytest.mark.usefixtures("scans")
def test_a_scan_whose_pages_cannot_be_pictured_is_left_out_saying_why(home: Path, found: Unpictured | Refused) -> None:
    ocr = FakeOcr()
    painting = Scanning(OcrSetting.ON, lambda: ocr, _painted(found))
    assert indexed(home, painting).unreadable == 1
    (unread,) = unreadable_files(home)
    assert (unread.problem, ocr.read) == (f"a scan whose pages could not be pictured: {found.problem}", [])


SIFT_2_SKIPPED = (
    "a scan; sift reads scans on a GPU, and this machine has none; SIFT_OCR=on reads them on the CPU, slowly"
)


def left_as_sift_2_left_a_scan_it_had_no_gpu_for(home: Path) -> None:
    (collection,) = known_collections(home)
    with contextlib.closing(sqlite3.connect(collection.store)) as store, store:
        _ = store.execute("UPDATE unreadable SET skipped_under = 'auto', problem = ?", (SIFT_2_SKIPPED,))


@pytest.mark.usefixtures("scans")
def test_a_scan_sift_2_skipped_for_want_of_a_gpu_is_read_by_the_next_index_with_nothing_for_the_user_to_do(
    home: Path,
) -> None:
    assert indexed(home, scanning(FakeOcr(), OcrSetting.OFF)).unreadable == 1
    left_as_sift_2_left_a_scan_it_had_no_gpu_for(home)
    assert [(each.path, each.problem) for each in unreadable_files(home)] == [("scan.pdf", SIFT_2_SKIPPED)]
    ocr = FakeOcr(CPU)
    assert indexed(home, scanning(ocr)).unreadable == 0
    assert (ocr.read, text_of(home, "scans/scan.pdf")) == ([2], READ)
