import pytest

from tests.mails import only, read_file

PAGE = "<html><head>{meta}<title>T</title></head><body><h1>Überschrift</h1><p>Müller, Straße, café</p></body></html>"
TEXT = "# Überschrift\n\nMüller, Straße, café\n"
BYTE_ORDER_MARK = "\N{ZERO WIDTH NO-BREAK SPACE}"
CYRILLIC = "<meta charset=koi8-r>"
AS_CYRILLIC = str.maketrans({letter: letter.encode("cp1252").decode("koi8-r") for letter in "Üüßé"})
RUSSIAN = "<html><head><meta charset={charset}></head><body><h1>Привет</h1><p>Щи, ёлка</p></body></html>"
RUSSIAN_TEXT = "# Привет\n\nЩи, ёлка\n"
ENGLISH = "<html><body><h1>Hello</h1><p>Plain words.</p></body></html>"
ENGLISH_TEXT = "# Hello\n\nPlain words.\n"


def page(meta: str = "") -> str:
    return PAGE.format(meta=meta)


def russian(charset: str) -> bytes:
    return RUSSIAN.format(charset=charset).encode(charset)


@pytest.mark.parametrize(
    "raw",
    [
        page('<meta charset="windows-1252">').encode("cp1252"),
        page('<meta http-equiv="Content-Type" content="text/html; charset=iso-8859-1">').encode("latin-1"),
        page('<meta charset="iso-8859-1">').encode("latin-1"),
        page('<meta charset="iso-8859-1">').encode(),
        page().encode("cp1252"),
        (BYTE_ORDER_MARK + page()).encode("utf-16-le"),
        (BYTE_ORDER_MARK + page()).encode("utf-16-be"),
        page().encode("utf-8-sig"),
        page().encode(),
        page('<meta charset="utf-8">').encode(),
    ],
)
def test_a_web_page_reads_in_the_encoding_it_was_saved_in(raw: bytes) -> None:
    found = only(raw, "page.html")
    assert (found.title, found.text) == ("Überschrift", TEXT)
    assert only(raw, "PAGE.HTM").text == TEXT


def test_a_meta_naming_an_encoding_sift_does_not_know_is_passed_over() -> None:
    assert only(page('<meta charset="x-klingon">').encode("cp1252"), "page.html").text == TEXT


def test_a_meta_after_the_first_kilobyte_is_not_read() -> None:
    assert only(page(f"<!--{' ' * 1_024}-->{CYRILLIC}").encode("cp1252"), "page.html").text == TEXT
    assert only(page(CYRILLIC).encode("cp1252"), "page.html").text == TEXT.translate(AS_CYRILLIC)


def attached(charset: str, raw: bytes) -> bytes:
    head = (
        "Subject: x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\n"
        f"Content-Type: text/html; charset={charset}\r\nContent-Disposition: attachment; filename=page.html\r\n"
        "Content-Transfer-Encoding: 8bit\r\n\r\n"
    )
    return head.encode() + raw + b"\r\n--b--\r\n"


@pytest.mark.parametrize(
    "charset, raw, text",
    [
        ("koi8-r", page().encode("cp1252"), TEXT.translate(AS_CYRILLIC)),
        ("koi8-r", page('<meta charset="windows-1252">').encode("cp1252"), TEXT.translate(AS_CYRILLIC)),
        ("x-klingon", page(CYRILLIC).encode("cp1252"), TEXT.translate(AS_CYRILLIC)),
        ("iso-8859-1", page(CYRILLIC).encode("cp1252"), TEXT),
        ("koi8-r", page().encode(), TEXT),
        ("utf-8", page('<meta charset="windows-1252">').encode("cp1252"), TEXT),
        ('"UTF-8"', page().encode("cp1252"), TEXT),
        ("unicode-1-1-utf-8", page('<meta charset="windows-1252">').encode("cp1252"), TEXT),
        ("us-ascii", russian("koi8-r"), RUSSIAN_TEXT),
        ("ASCII", russian("windows-1251"), RUSSIAN_TEXT),
        ('"utf-8\N{NULL}"', russian("koi8-r"), RUSSIAN_TEXT),
        ("x" * 300, russian("koi8-r"), RUSSIAN_TEXT),
        ("x-cp1251", RUSSIAN.format(charset="x-klingon").encode("cp1251"), RUSSIAN_TEXT),
        ("utf-16", page().encode("ascii", "xmlcharrefreplace"), TEXT),
        ("utf-16", RUSSIAN.format(charset="utf-16").encode("utf-16-le"), RUSSIAN_TEXT),
        ("utf-16le", RUSSIAN.format(charset="utf-16").encode("utf-16-le"), RUSSIAN_TEXT),
        ("utf-16be", RUSSIAN.format(charset="utf-16").encode("utf-16-be"), RUSSIAN_TEXT),
        ("utf-16", ENGLISH.encode("utf-16-le"), ENGLISH_TEXT),
    ],
)
def test_a_web_page_attached_to_a_mail_reads_in_the_charset_its_part_names(charset: str, raw: bytes, text: str) -> None:
    _, found = read_file(attached(charset, raw), "m.eml").documents
    assert (found.key, found.text) == ("page.html", text)
