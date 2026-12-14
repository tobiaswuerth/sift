import io
import zlib
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path

from PIL import Image

from sift.api.events import Event, Noted
from sift.api.indexing import IndexCollections, Indexed
from sift.app.documents import documents
from sift.app.filing import Readers
from sift.app.indexing import index
from sift.app.scans import Scanning
from sift.domain.text.documents import Conversion, Unread
from sift.domain.text.scans import MOST_PAGES, MOST_SLOW_PAGES, OCR_FIELD, PAGES_AT_ONCE, OcrSetting
from sift.inference.hub import OCR_MODEL
from sift.ingest.pages import PNG_SIGNATURE
from tests.homes import asked
from tests.later import later, pictured_here, reading
from tests.mails import convert
from tests.ocr import FakeOcr

A4_AT_150_DPI = (1240, 1754)
A4_IN_POINTS = (595, 842)
READ = ("scan", "read page 1\n\nread page 2", OCR_MODEL)


@dataclass(slots=True)
class Converting:
    names: list[str] = field(default_factory=list[str])
    failing: tuple[str, ...] = ()

    def __call__(self, raw: bytes, name: str) -> Conversion:
        self.names.append(name)
        return Unread("the converter failed") if name in self.failing else convert(raw, name)


def scanning(
    ocr: FakeOcr,
    setting: OcrSetting = OcrSetting.ON,
    pages: int = MOST_PAGES,
    slow_pages: int = MOST_SLOW_PAGES,
    at_once: int = PAGES_AT_ONCE,
) -> Scanning:
    return Scanning(setting, lambda: ocr, pictured_here, pages, most_slow_pages=slow_pages, pages_at_once=at_once)


def indexed(
    home: Path, ocr: Scanning, said: list[Event] | None = None, converting: Converting | None = None
) -> Indexed:
    heard: list[Event] = [] if said is None else said
    readers = Readers(clock=later, files=reading(converting=converting or Converting()), scanning=ocr)
    (one,) = index(home, IndexCollections(), heard.append, readers=readers).collections
    assert isinstance(one.outcome, Indexed)
    return one.outcome


def text_of(home: Path, id_: str) -> tuple[str, str, object] | None:
    found = documents(home, asked(id_, fields=(OCR_FIELD,))).found
    return (found[0].title, found[0].text, (found[0].fields or {}).get(OCR_FIELD)) if found else None


def notes(said: list[Event]) -> list[str]:
    return [each.text for each in said if isinstance(each, Noted)]


def _inked(size: tuple[int, int]) -> Image.Image:
    picture = Image.new("RGB", size, "white")
    width, height = size
    picture.paste("black", (width // 8, height // 8, width // 2, height // 8 + max(1, height // 50)))
    return picture


def scan(pages: int = 1, size: tuple[int, int] = A4_AT_150_DPI) -> bytes:
    return scan_sized([size] * pages)


def scan_sized(sizes: Sequence[tuple[int, int]]) -> bytes:
    pictures = [_inked(size) for size in sizes]
    held = io.BytesIO()
    pictures[0].save(held, "PDF", resolution=150, save_all=True, append_images=pictures[1:])
    return held.getvalue()


def picture(size: tuple[int, int], kind: str = "PNG", mode: str = "RGB") -> bytes:
    held = io.BytesIO()
    Image.new(mode, size, "white").save(held, kind)
    return held.getvalue()


def chunk(kind: bytes, data: bytes) -> bytes:
    return len(data).to_bytes(4) + kind + data + zlib.crc32(kind + data).to_bytes(4)


def chunks_of(png: bytes) -> list[tuple[bytes, bytes]]:
    found, at = list[tuple[bytes, bytes]](), len(PNG_SIGNATURE)
    while at < len(png):
        length = int.from_bytes(png[at : at + 4])
        found.append((png[at + 4 : at + 8], png[at + 8 : at + 8 + length]))
        at += 12 + length
    return found


def png_of(chunks: Sequence[tuple[bytes, bytes]]) -> bytes:
    return PNG_SIGNATURE + b"".join(chunk(kind, data) for kind, data in chunks)


def text_first(page: bytes) -> bytes:
    return png_of([(b"tEXt", (16).to_bytes(4) * 2), *chunks_of(page)])


def with_chunk(page: bytes, kind: bytes, data: bytes) -> bytes:
    header, *rest = chunks_of(page)
    return png_of([header, (kind, data), *rest])


def with_header(page: bytes, header: bytes) -> bytes:
    _, *rest = chunks_of(page)
    return png_of([(b"IHDR", header), *rest])


def with_data(page: bytes, data: bytes) -> bytes:
    return png_of([(kind, data if kind == b"IDAT" else held) for kind, held in chunks_of(page)])


def split_data(page: bytes, parts: int) -> bytes:
    held = chunks_of(page)
    data = b"".join(each for kind, each in held if kind == b"IDAT")
    step = -(-len(data) // parts)
    split = [(b"IDAT", data[at * step : (at + 1) * step]) for at in range(parts)]
    return png_of([held[0], *split, (b"IEND", b"")])


def corrupted(page: bytes) -> bytes:
    at = page.index(b"IDAT") + 6
    return page[:at] + bytes([page[at] ^ 0xFF]) + page[at + 1 :]


def blank_pdf(boxes: Sequence[tuple[float, float]] = (A4_IN_POINTS,), missing: int = 0) -> bytes:
    pages = [f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] >>" for width, height in boxes]
    kids = " ".join(f"{at} 0 R" for at in range(3, 3 + len(pages) + missing))
    objects = ["<< /Type /Catalog /Pages 2 0 R >>", f"<< /Type /Pages /Kids [{kids}] /Count {len(pages) + missing} >>"]
    held, offsets = "%PDF-1.4\n", list[int]()
    for number, each in enumerate([*objects, *pages], 1):
        offsets.append(len(held))
        held += f"{number} 0 obj\n{each}\nendobj\n"
    table = "".join(f"{offset:010d} 00000 n \n" for offset in offsets)
    count = len(offsets) + 1
    trailer = f"trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{len(held)}\n%%EOF\n"
    return (held + f"xref\n0 {count}\n0000000000 65535 f \n{table}{trailer}").encode()
