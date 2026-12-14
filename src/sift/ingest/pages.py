import io
import zlib

import pypdfium2
from PIL import Image

from sift.domain.text.scans import LONGEST, MOST_PAGES, page_scale
from sift.ingest.pictured import Pages, Pictured, Unpictured

PICTURED_AS = "PNG"
COLOURS = "RGB"
PNG_SIGNATURE = bytes([137, 80, 78, 71, 13, 10, 26, 10])
HEADER, DATA, END = b"IHDR", b"IDAT", b"IEND"
AS_PICTURED = bytes([8, 2, 0, 0, 0])
SIDE_BYTES = 4
CHUNK_BYTES = 12
MOST_CHUNKS = 1 << 10


def _pictured(page: pypdfium2.PdfPage) -> bytes:
    width, height = page.get_size()
    held = io.BytesIO()
    page.render(scale=page_scale(width, height)).to_pil().convert(COLOURS).save(held, PICTURED_AS)
    return held.getvalue()


def _each_page(pdf: pypdfium2.PdfDocument, at: int) -> bytes:
    page = pdf[at]
    try:
        return _pictured(page)
    finally:
        page.close()


def _all_pages(pdf: pypdfium2.PdfDocument, first: int, most: int) -> Pictured:
    try:
        return Pages(tuple(_each_page(pdf, at) for at in range(first, min(len(pdf), first + most))), len(pdf))
    except pypdfium2.PdfiumError as error:
        return Unpictured(str(error))


def pages(raw: bytes, first: int = 0, most: int = MOST_PAGES) -> Pictured:
    try:
        pdf = pypdfium2.PdfDocument(raw)
    except pypdfium2.PdfiumError as error:
        return Unpictured(str(error))
    try:
        return _all_pages(pdf, first, most)
    finally:
        pdf.close()


def _chunks(picture: bytes) -> list[tuple[bytes, bytes]] | None:
    found, at = list[tuple[bytes, bytes]](), len(PNG_SIGNATURE)
    while at < len(picture) and len(found) < MOST_CHUNKS:
        end = at + CHUNK_BYTES + int.from_bytes(picture[at : at + SIDE_BYTES])
        kind, data = picture[at + 4 : at + 8], picture[at + 8 : end - 4]
        if end > len(picture) or zlib.crc32(kind + data) != int.from_bytes(picture[end - 4 : end]):
            return None
        found.append((kind, data))
        at = end
    return found if at == len(picture) else None


def _sides(chunks: list[tuple[bytes, bytes]]) -> tuple[int, int] | None:
    kinds = [kind for kind, _ in chunks]
    if kinds[:1] != [HEADER] or kinds[-1:] != [END] or chunks[-1][1] or {*kinds[1:-1]} != {DATA}:
        return None
    header = chunks[0][1]
    if header[2 * SIDE_BYTES :] != AS_PICTURED:
        return None
    return int.from_bytes(header[:SIDE_BYTES]), int.from_bytes(header[SIDE_BYTES : 2 * SIDE_BYTES])


def fits_a_page(picture: bytes) -> bool:
    chunks = _chunks(picture)
    sides = None if chunks is None else _sides(chunks)
    if sides is None or max(sides) > LONGEST:
        return False
    try:
        with Image.open(io.BytesIO(picture), formats=(PICTURED_AS,)) as opened:
            opened.load()
    except OSError:
        return False
    return True
