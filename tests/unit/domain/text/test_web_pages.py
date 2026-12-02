import codecs

import pytest
from hypothesis import assume, given
from hypothesis import strategies as st

from sift.domain.text.charsets import ASCII_CHARSETS, CHARSETS, LABELS, META_CHARSETS
from sift.domain.text.decoding import decoded
from sift.domain.text.web_pages import PRESCAN_BYTES, web_page_text

WORDS = "Müller, Straße".encode("cp1252")
BYTE_ORDER_MARK = "\N{ZERO WIDTH NO-BREAK SPACE}"
CYRILLIC = "<meta charset=koi8-r>"
COMMENT = "<!---->"
KILOBYTE = 1_024


def ending_at(meta: str, end: int) -> str:
    return f"<!--{' ' * (end - len(COMMENT) - len(meta))}-->{meta}"


def read_as(head: str) -> str:
    raw = head.encode() + WORDS
    readings = {encoding: raw.decode(encoding, "replace") for encoding in ("koi8-r", "cp1251", "cp1252", "utf-8")}
    (encoding,) = (encoding for encoding, text in readings.items() if text == web_page_text(raw))
    return encoding


@pytest.mark.parametrize(
    "head",
    [
        "<meta charset=koi8-r>",
        '<META CHARSET="KOI8-R">',
        "<meta/charset=' koi8-r '>",
        '<meta http-equiv="Content-Type" content="text/html; charset=koi8-r">',
        "<meta content='text/html; charset=\"koi8-r\"' http-equiv=CONTENT-TYPE>",
        '<meta http-equiv=content-type content="charsetx; charset = koi8-r">',
        "<meta charset=koi8-r charset=cp1251>",
        "<meta charset=klingon><meta charset=koi8-r>",
        "<!doctype html><?xml version='1.0'?></p><!-->< a<p title='<meta charset=cp1251>'><meta charset=koi8-r>",
        ending_at(CYRILLIC, KILOBYTE),
    ],
)
def test_a_meta_says_the_encoding_of_a_page(head: str) -> None:
    assert read_as(head) == "koi8-r"


def test_a_charset_attribute_comes_before_the_content_of_a_meta() -> None:
    assert read_as('<meta http-equiv=content-type content="charset=koi8-r" charset=cp1251>') == "cp1251"


@pytest.mark.parametrize(
    "head",
    [
        "",
        "<meta charset=klingon>",
        "<meta charset=klingon http-equiv=content-type content='charset=koi8-r'>",
        '<meta content="text/html; charset=koi8-r">',
        '<meta http-equiv=refresh content="charset=koi8-r">',
        '<meta http-equiv=content-type content="charset=\'koi8-r">',
        "<meta http-equiv=content-type content='text/html'>",
        "<!-- <meta charset=koi8-r> -->",
        "<!-- <meta charset=koi8-r>",
        "<metadata charset=koi8-r>",
        "<p title='<meta charset=koi8-r>'>",
        "<! <meta charset=koi8-r> >",
        f"<!--{' ' * PRESCAN_BYTES}--><meta charset=koi8-r>",
        ending_at(CYRILLIC, KILOBYTE + 1),
        ending_at(CYRILLIC, KILOBYTE + len(CYRILLIC)),
    ],
)
def test_a_page_whose_meta_says_no_encoding_sift_knows_reads_as_any_text_file(head: str) -> None:
    assert read_as(head) == "cp1252"


@pytest.mark.parametrize("label", ["utf-16", "UTF-16LE", "utf-16be", "unicode", "utf-8"])
def test_a_meta_naming_utf16_means_utf8_as_its_own_bytes_could_not_be_read_otherwise(label: str) -> None:
    raw = f'<meta charset="{label}">Müller'.encode()
    assert web_page_text(raw) == raw.decode()
    assert read_as(f"<meta charset={label}>") == "utf-8"


def test_a_meta_naming_the_user_defined_encoding_reads_as_windows_1252() -> None:
    assert read_as("<meta charset=x-user-defined>") == "cp1252"


@pytest.mark.parametrize("head", ["<meta charset=koi8-r>", '<meta http-equiv=content-type content="charset=latin1">'])
def test_a_page_whose_bytes_are_utf8_reads_as_utf8_whatever_its_meta_says(head: str) -> None:
    raw = f"{head}Müller".encode()
    assert web_page_text(raw) == raw.decode()


def test_a_page_of_ascii_bytes_reads_in_the_encoding_its_meta_says() -> None:
    text = "<meta charset=iso-2022-jp>見積書"
    assert web_page_text(text.encode("iso2022_jp")) == text


@pytest.mark.parametrize("encoding", ["utf-8", "utf-16-le", "utf-16-be", "utf-32-le", "utf-32-be"])
def test_a_byte_order_mark_comes_before_any_meta(encoding: str) -> None:
    text = "<meta charset=koi8-r>Müller"
    assert web_page_text((BYTE_ORDER_MARK + text).encode(encoding)) == text


@pytest.mark.parametrize(
    "transport, encoding",
    [("windows-1251", "cp1251"), (" CP1251 ", "cp1251"), ("x-klingon", "koi8-r"), (None, "koi8-r")],
)
def test_a_charset_the_page_came_with_comes_before_its_meta(transport: str | None, encoding: str) -> None:
    raw = CYRILLIC.encode() + WORDS
    assert web_page_text(raw, transport) == raw.decode(encoding)


@pytest.mark.parametrize("transport, encoding", [("utf-16", "utf-16-le"), ("utf-16be", "utf-16-be")])
def test_a_page_sent_as_utf16_reads_as_utf16(transport: str, encoding: str) -> None:
    assert web_page_text("Müller".encode(encoding), transport) == "Müller"


@pytest.mark.parametrize("transport", ["utf-16", "UTF-16LE", "utf-16be", "unicode"])
def test_a_page_of_ascii_bytes_sent_as_utf16_reads_as_ascii(transport: str) -> None:
    for raw in (b"<html><p>Hello world</p></html>", CYRILLIC.encode() + b"<p>Hello</p>"):
        assert web_page_text(raw, transport) == raw.decode()


@pytest.mark.parametrize(
    "transport, encoding", [("utf-16", "utf-16-le"), ("UTF-16LE", "utf-16-le"), ("utf-16be", "utf-16-be")]
)
@pytest.mark.parametrize("text", ["<html><p>Hello world</p></html>", "<html><h1>Привет</h1></html>"])
def test_a_page_in_utf16_without_a_byte_order_mark_sent_as_utf16_reads_as_utf16(
    transport: str, encoding: str, text: str
) -> None:
    raw = text.encode(encoding)
    assert raw.isascii()
    assert web_page_text(raw, transport) == text


def test_a_page_of_ascii_bytes_sent_in_an_encoding_that_reads_ascii_as_ascii_reads_in_it() -> None:
    text = "<p>見積書</p>"
    assert web_page_text(text.encode("iso2022_jp"), "iso-2022-jp") == text


def test_a_byte_order_mark_and_utf8_come_before_the_charset_a_page_came_with() -> None:
    text = "<meta charset=koi8-r>Müller"
    assert web_page_text((BYTE_ORDER_MARK + text).encode("utf-16-be"), "iso-8859-1") == text
    assert web_page_text(text.encode(), "iso-8859-1") == text


@given(st.binary(max_size=200))
def test_a_page_without_tags_reads_as_any_text_file(raw: bytes) -> None:
    assume(b"<" not in raw)
    assert web_page_text(raw) == decoded(raw)


def test_every_label_names_an_encoding_python_reads_and_those_for_ascii_read_it_as_ascii() -> None:
    assert {encoding for encoding, _ in LABELS} == set(CHARSETS.values())
    assert all(codecs.lookup(encoding) for encoding in CHARSETS.values())
    assert len(CHARSETS) == sum(len(labels.split()) for _, labels in LABELS)
    assert CHARSETS.keys() == META_CHARSETS.keys()
    assert {CHARSETS[label] for label in CHARSETS.keys() - ASCII_CHARSETS.keys()} == {"utf-16-le", "utf-16-be"}
    for encoding in (*META_CHARSETS.values(), *ASCII_CHARSETS.values()):
        assert b"<meta charset=a>".decode(encoding) == "<meta charset=a>"
