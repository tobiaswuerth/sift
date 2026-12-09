import io

import pypdfium2
from PIL import Image

from sift.domain.text.scans import LONGEST, MOST_PAGES, page_scale
from sift.ingest.pictured import Pages, Pictured, Unpictured

PICTURED_AS = "PNG"
COLOURS = "RGB"
PNG_SIGNATURE = bytes([137, 80, 78, 71, 13, 10, 26, 10])
HEADER = b"IHDR"
SIDE_BYTES = 4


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


def _all_pages(pdf: pypdfium2.PdfDocument, most: int) -> Pictured:
    try:
        return Pages(tuple(_each_page(pdf, at) for at in range(min(len(pdf), most))), len(pdf))
    except pypdfium2.PdfiumError as error:
        return Unpictured(str(error))


def pages(raw: bytes, most: int = MOST_PAGES) -> Pictured:
    try:
        pdf = pypdfium2.PdfDocument(raw)
    except pypdfium2.PdfiumError as error:
        return Unpictured(str(error))
    try:
        return _all_pages(pdf, most)
    finally:
        pdf.close()


def _sides(picture: bytes) -> tuple[int, int] | None:
    if picture[:8] != PNG_SIGNATURE or picture[12:16] != HEADER:
        return None
    return int.from_bytes(picture[16 : 16 + SIDE_BYTES]), int.from_bytes(picture[20 : 20 + SIDE_BYTES])


def fits_a_page(picture: bytes) -> bool:
    sides = _sides(picture)
    if sides is None or max(sides) > LONGEST:
        return False
    try:
        with Image.open(io.BytesIO(picture), formats=(PICTURED_AS,)) as opened:
            opened.verify()
        with Image.open(io.BytesIO(picture), formats=(PICTURED_AS,)) as opened:
            opened.load()
    except (OSError, SyntaxError):
        return False
    return True
