import posixpath
import re
from collections.abc import Mapping
from enum import Enum, auto
from pathlib import PurePosixPath, PureWindowsPath
from types import MappingProxyType


class FileKind(Enum):
    NOTE = auto()
    RECORDS = auto()
    DOCUMENT = auto()
    MAIL = auto()


NOTES = (".md", ".markdown", ".txt")
RECORDS = (".jsonl", ".ndjson")
WEB_PAGES = (".html", ".htm")
DOCUMENTS = (".pdf", ".docx", ".pptx", ".xlsx", ".odt", ".odp", ".ods", ".rtf", ".epub", *WEB_PAGES)
MAILS = (".eml",)
KINDS: Mapping[str, FileKind] = MappingProxyType(
    {
        **dict.fromkeys(NOTES, FileKind.NOTE),
        **dict.fromkeys(RECORDS, FileKind.RECORDS),
        **dict.fromkeys(DOCUMENTS, FileKind.DOCUMENT),
        **dict.fromkeys(MAILS, FileKind.MAIL),
    }
)
STREAMED = frozenset({FileKind.RECORDS})
READ_HERE = frozenset({FileKind.NOTE, FileKind.RECORDS})
KEYED = frozenset({FileKind.RECORDS, FileKind.MAIL})
CONVERTED = frozenset({FileKind.DOCUMENT, FileKind.MAIL})
KEY_MARK = "#"
STREAM_MARK = ":"
CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f]")
STEPS = frozenset({".", ".."})
WINDOWS_SEPARATORS = re.compile(r"[\\/]")


def windows_cannot_open(name: str, platform: str) -> bool:
    return platform == "win32" and name.endswith((".", " "))


def windows_reads_as_another(name: str, platform: str) -> bool:
    return windows_cannot_open(name, platform) or (platform == "win32" and STREAM_MARK in name)


def parts_of(relative: str, platform: str) -> list[str]:
    return WINDOWS_SEPARATORS.split(relative) if platform == "win32" else relative.split("/")


def stays_inside(relative: str, platform: str) -> bool:
    anchor = (PureWindowsPath if platform == "win32" else PurePosixPath)(relative).anchor
    return not anchor and STEPS.isdisjoint(parts_of(relative, platform))


def _extension(path: str) -> str:
    return posixpath.splitext(path)[1].lower()


def kind_of(path: str) -> FileKind | None:
    return KINDS.get(_extension(path))


def web_page(path: str) -> bool:
    return _extension(path) in WEB_PAGES


def streamed(path: str) -> bool:
    return kind_of(path) in STREAMED


def keyed_path(path: str, key: str) -> str:
    return f"{path}{KEY_MARK}{key}" if key else path


def public_id(collection: str, path: str, key: str) -> str:
    return f"{collection}/{keyed_path(path, key)}"


def split_keyed_path(relative: str) -> tuple[str, str]:
    at = relative.find(KEY_MARK)
    while at >= 0:
        if kind_of(relative[:at]) in KEYED:
            return relative[:at], relative[at + 1 :]
        at = relative.find(KEY_MARK, at + 1)
    return relative, ""
