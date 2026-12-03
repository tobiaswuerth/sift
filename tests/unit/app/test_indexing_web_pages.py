import contextlib
import os
from dataclasses import replace
from pathlib import Path

import pytest

from sift.api.collections import AddCollection
from sift.api.indexing import IndexCollections
from sift.app.collections import add
from sift.app.indexing import index
from sift.domain.text.documents import document
from sift.domain.text.notes import Document, digest
from sift.ingest.documents import convert
from sift.storage.catalog import known_collections
from sift.storage.documents import add_documents, kept, source_at
from sift.storage.forgetting import delete_documents
from sift.storage.keywords import writing_documents
from sift.storage.store import open_store
from tests.homes import quiet, reindexed, text_of
from tests.later import LATER
from tests.mails import mail_bytes, message, only, sample

PAGE = "<html><body><h1>Überschrift</h1><p>Herr Müller kauft Brötchen beim Bäcker.</p></body></html>"
TEXT = "# Überschrift\n\nHerr Müller kauft Brötchen beim Bäcker.\n"
TOUCHED_NS = 1_800_000_000_000_000_000


def as_210_read(raw: bytes, name: str, key: str = "") -> Document:
    read = document(raw, name, convert(raw, name))
    assert isinstance(read, Document)
    assert read.text != TEXT
    return replace(read, key=key)


def left_by_210(home: Path, path: str, read: Document) -> None:
    (notes,) = known_collections(home)
    with (
        contextlib.closing(open_store(Path(notes.store), notes.id)) as connection,
        writing_documents(connection) as transaction,
    ):
        source = source_at(transaction, path)
        assert source is not None
        held = [each for each in kept(transaction, source.id) if each.key == read.key]
        delete_documents(transaction, [each.id for each in held])
        add_documents(transaction, source.id, path, [read])


def indexed_home(tmp_path: Path, name: str, raw: bytes) -> tuple[Path, Path]:
    home, notes = tmp_path / "home", tmp_path / "notes"
    notes.mkdir()
    (notes / name).write_bytes(raw)
    add(home, AddCollection(str(notes)))
    index(home, IndexCollections(), quiet, readers=LATER)
    return home, notes / name


def touched(path: Path) -> None:
    os.utime(path, ns=(TOUCHED_NS, TOUCHED_NS))


def test_a_page_read_wrongly_before_reads_right_once_touched(tmp_path: Path) -> None:
    raw = PAGE.encode("cp1252")
    home, page = indexed_home(tmp_path, "k.html", raw)
    left_by_210(home, "k.html", as_210_read(raw, "k.html"))
    index(home, IndexCollections(), quiet, readers=LATER)
    assert text_of(home, "notes/k.html") != TEXT
    touched(page)
    index(home, IndexCollections(), quiet, readers=LATER)
    assert text_of(home, "notes/k.html") == TEXT


def test_a_page_read_wrongly_before_reads_right_when_named_to_index(tmp_path: Path) -> None:
    raw = PAGE.encode("cp1252")
    home, _ = indexed_home(tmp_path, "k.html", raw)
    left_by_210(home, "k.html", as_210_read(raw, "k.html"))
    assert [each.state for each in reindexed(home, "notes/k.html")] == ["changed"]
    assert text_of(home, "notes/k.html") == TEXT


def test_a_page_attached_to_a_mail_read_wrongly_before_reads_right_once_the_mail_is_touched(tmp_path: Path) -> None:
    raw = PAGE.encode("cp1252")
    home, mail = indexed_home(tmp_path, "m.eml", mail_bytes(message(attachments=[("k.html", raw, "text/html")])))
    left_by_210(home, "m.eml", as_210_read(raw, "k.html", "k.html"))
    touched(mail)
    index(home, IndexCollections(), quiet, readers=LATER)
    assert text_of(home, "notes/m.eml#k.html") == TEXT


@pytest.mark.parametrize("raw, name", [(PAGE.encode(), "k.html"), (PAGE.encode("ascii", "xmlcharrefreplace"), "k.htm")])
def test_a_page_read_as_it_is_saved_keeps_the_digest_of_its_bytes(raw: bytes, name: str) -> None:
    assert only(raw, name).digest == digest(raw)


def test_a_document_other_than_a_page_keeps_the_digest_of_its_bytes() -> None:
    raw = sample(".pdf").read_bytes()
    assert only(raw, "sample.pdf").digest == digest(raw)
