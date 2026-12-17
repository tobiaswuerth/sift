import multiprocessing
import shutil
from functools import partial
from pathlib import Path

from sift.domain.text.documents import Again, Refused
from sift.ingest import converter
from sift.ingest.documents import converting
from sift.ingest.readers import ToRead, reading_files
from sift.ingest.sandbox import answered, reader_failed, sandboxed
from tests.mails import mail_bytes, message, sample
from tests.sandboxed import (
    converting_rust_panicking,
    converting_then_failing,
    loaded_noted,
    noted_loop,
    unloadable,
)
from tests.unit.ingest.sandboxes import PATIENT, asked


def test_a_reader_process_converts_its_documents_on_one_event_loop_it_closes_as_it_ends(tmp_path: Path) -> None:
    files, loops = tmp_path / "files", tmp_path / "loops"
    files.mkdir()
    loops.mkdir()
    for number in range(10):
        _ = shutil.copy(sample(".html"), files / f"page{number}.html")
        offer = message(body=None, html=f"<p>Offer {number}</p>", headers={"Subject": f"Offer {number}"})
        (files / f"offer{number}.eml").write_bytes(mail_bytes(offer))
    opened = partial(reading_files, partial(converting, partial(converter.converting, partial(noted_loop, loops))))
    with sandboxed(opened, PATIENT, workers=1) as reading:
        found = dict(answered(reading(asked(*sorted(files.iterdir())))))
    assert [type(found[at]).__name__ for at in sorted(found)] == ["FileRead"] * 20
    assert [note.read_text() for note in loops.iterdir()] == ["closed"]


def _converted_and_not(folder: Path) -> list[ToRead]:
    folder.mkdir()
    (folder / "plain.eml").write_bytes(mail_bytes(message(headers={"Subject": "Plain"})))
    _ = shutil.copy(sample(".html"), folder / "page.html")
    offer = message(body=None, html="<p>Offer</p>", headers={"Subject": "Offer"})
    (folder / "offer.eml").write_bytes(mail_bytes(offer))
    return asked(folder / "plain.eml", folder / "page.html", folder / "offer.eml")


def test_a_converter_that_cannot_be_loaded_refuses_each_file_that_needs_it_and_the_reading_goes_on(
    tmp_path: Path,
) -> None:
    files = _converted_and_not(tmp_path / "files")
    with sandboxed(partial(reading_files, partial(converting, unloadable)), PATIENT, workers=1) as reading:
        found = dict(answered(reading(files)))
    failed = reader_failed("ImportError: DLL load failed while importing the converter")
    assert (type(found[0]).__name__, found[1], found[2]) == ("FileRead", failed, failed)
    assert multiprocessing.active_children() == []


def test_a_reader_loads_the_converter_for_its_first_document_and_not_before(tmp_path: Path) -> None:
    files, loads = _converted_and_not(tmp_path / "files"), tmp_path / "loads"
    loads.mkdir()
    opened = partial(reading_files, partial(converting, partial(loaded_noted, loads)))
    with sandboxed(opened, PATIENT, workers=1) as reading:
        plain = dict(answered(reading(files[:1])))
        loaded_for_plain = list(loads.iterdir())
        rest = dict(answered(reading(files[1:])))
    assert (type(plain[0]).__name__, loaded_for_plain) == ("FileRead", [])
    assert ([type(each).__name__ for each in rest.values()], len(list(loads.iterdir()))) == (["FileRead"] * 2, 1)


def test_a_converter_that_panics_leaves_its_file_unread_and_its_reader_reading_on(tmp_path: Path) -> None:
    files = _converted_and_not(tmp_path / "files")
    opened = partial(reading_files, partial(converting, converting_rust_panicking))
    with sandboxed(opened, PATIENT, workers=1) as reading:
        panicked = dict(answered(reading(files[1:2])))
        readers = [process.pid for process in multiprocessing.active_children()]
        plain = dict(answered(reading(files[:1])))
        assert [process.pid for process in multiprocessing.active_children()] == readers
    unread = Refused("the converter failed: rust future panicked: index out of bounds", Again.NEXT_RELEASE)
    assert (panicked, type(plain[0]).__name__, len(readers)) == ({0: unread}, "FileRead", 1)


def test_a_reader_that_fails_after_converting_closes_its_event_loop_as_it_ends(tmp_path: Path) -> None:
    page, loops = tmp_path / "page.html", tmp_path / "loops"
    _ = shutil.copy(sample(".html"), page)
    loops.mkdir()
    with sandboxed(partial(converting_then_failing, loops), PATIENT, workers=1) as reading:
        found = dict(answered(reading(asked(page))))
    assert found == {0: reader_failed("ValueError: a reader's bug after converting")}
    assert [note.read_text() for note in loops.iterdir()] == ["closed"]
