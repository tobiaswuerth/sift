import codecs
import re
from collections.abc import Mapping

from sift.domain.text.charsets import ASCII_CHARSETS, CHARSETS, META_CHARSETS, UTF16
from sift.domain.text.decoding import UTF16_MARKS, UTF32_MARKS, decoded, utf8_text

PRESCAN_BYTES = 1_024
MARKS = (codecs.BOM_UTF8, *UTF16_MARKS, *UTF32_MARKS)
NUL = b"\x00"
SPACE = "\t\n\f\r "
SPACES = rb"[\t\n\f\r ]*"
VALUE = rb"(?:\"([^\"]*)\"|'([^']*)'|([^\t\n\f\r >]*))"
NAMED = rb"[\t\n\f\r /]*([^\t\n\f\r />][^\t\n\f\r />=]*)(?:" + SPACES + b"=" + SPACES + VALUE + b")?"
ATTRIBUTE = re.compile(NAMED)
TAG = re.compile(
    b"|".join(
        (
            rb"<!--(?:-?>|.*?-->|.*)",
            rb"<meta(?=[\t\n\f\r /])(?P<meta>(?:" + NAMED + rb")*)(?P<closed>[\t\n\f\r /]*>)?",
            rb"</?[a-z][^\t\n\f\r >]*(?:" + NAMED + rb")*",
            rb"<[!/?][^>]*",
        )
    ),
    re.IGNORECASE | re.DOTALL,
)
CONTENT_CHARSET = re.compile(
    rb"charset" + SPACES + b"=" + SPACES + rb"(?:\"([^\"]*)\"|'([^']*)'|([^\t\n\f\r ;\"'][^\t\n\f\r ;]*))?"
)
VALUE_GROUPS = 3


def web_page_text(raw: bytes, transport: str | None = None) -> str:
    if raw.startswith(MARKS):
        return decoded(raw)
    ascii_only = raw.isascii()
    text = None if ascii_only else utf8_text(raw)
    if text is not None:
        return text
    charsets = ASCII_CHARSETS if ascii_only else CHARSETS
    encoding = _sent(transport, charsets) or utf16_sent(raw, transport) or _declared(raw[:PRESCAN_BYTES])
    return decoded(raw) if encoding is None else raw.decode(encoding, "replace")


def utf16_sent(raw: bytes, label: str | None) -> str | None:
    if label is None or NUL not in raw or not raw.isascii():
        return None
    encoding = encoding_named(label)
    return encoding if encoding in UTF16 else None


def _sent(transport: str | None, charsets: Mapping[str, str]) -> str | None:
    return None if transport is None else encoding_named(transport, charsets)


def encoding_named(label: str, charsets: Mapping[str, str] = CHARSETS) -> str | None:
    return charsets.get(label.lower().strip(SPACE))


def _declared(head: bytes) -> str | None:
    for tag in TAG.finditer(head):
        if tag["closed"] and (encoding := _meta_encoding(tag["meta"])):
            return encoding
    return None


def _meta_encoding(attributes: bytes) -> str | None:
    named = dict(reversed([(found[1].lower(), _value(found).lower()) for found in ATTRIBUTE.finditer(attributes)]))
    if b"charset" in named:
        return _encoding(named[b"charset"])
    if named.get(b"http-equiv") != b"content-type":
        return None
    content = CONTENT_CHARSET.search(named.get(b"content", b""))
    return _encoding(_value(content)) if content else None


def _value(found: re.Match[bytes]) -> bytes:
    return b"".join(part for part in found.groups()[-VALUE_GROUPS:] if part)


def _encoding(label: bytes) -> str | None:
    return META_CHARSETS.get(label.decode("latin-1").strip(SPACE))
