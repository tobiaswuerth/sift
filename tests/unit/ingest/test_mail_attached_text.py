import base64

import pytest

from tests.mails import read_file

MIXED = b"Subject: x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n"
BODY = b"--b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nPlain words.\r\n"


def attached_note(charset: str, data: bytes) -> bytes:
    head = (
        f"--b\r\nContent-Type: text/plain; charset={charset}\r\n"
        "Content-Disposition: attachment; filename=note.txt\r\nContent-Transfer-Encoding: base64\r\n\r\n"
    )
    encoded = base64.encodebytes(data).replace(b"\n", b"\r\n")
    return MIXED + BODY + head.encode() + encoded + b"--b--\r\n"


def note_text(raw: bytes) -> str:
    found = read_file(raw, "m.eml")
    assert found.problems == ()
    _, note = found.documents
    assert note.key == "note.txt"
    return note.text


@pytest.mark.parametrize(
    "charset, encoding", [("utf-16", "utf-16-le"), ("UTF-16LE", "utf-16-le"), ("utf-16be", "utf-16-be")]
)
@pytest.mark.parametrize("text", ["Привет, мир", "Hello world"])
def test_an_attached_text_in_utf16_without_a_byte_order_mark_named_utf16_reads_as_utf16(
    charset: str, encoding: str, text: str
) -> None:
    assert note_text(attached_note(charset, text.encode(encoding))) == text


@pytest.mark.parametrize("charset", ["utf-16", "utf-16le", "utf-16be"])
def test_an_attached_text_of_ascii_bytes_named_utf16_reads_as_ascii(charset: str) -> None:
    assert note_text(attached_note(charset, b"Hello world")) == "Hello world"


@pytest.mark.parametrize("charset", ["utf-16", "utf-16le", "utf-16be"])
def test_an_attached_text_valid_as_utf8_beyond_ascii_reads_as_utf8_whatever_its_part_names(charset: str) -> None:
    assert note_text(attached_note(charset, "Grüße aus Zürich".encode())) == "Grüße aus Zürich"
