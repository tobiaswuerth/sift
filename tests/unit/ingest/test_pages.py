import io
import zlib

import pytest
from PIL import Image

from sift.domain.text.scans import LONGEST
from sift.ingest.pages import MOST_CHUNKS, fits_a_page, pages
from sift.ingest.pictured import Pages, Unpictured
from tests.scans import (
    blank_pdf,
    chunks_of,
    corrupted,
    picture,
    png_of,
    scan,
    scan_sized,
    split_data,
    text_first,
    with_chunk,
    with_data,
    with_header,
)

A5_IN_POINTS = (419.53, 595.28)


def sizes(found: Pages | Unpictured) -> tuple[int, list[tuple[int, int]]]:
    assert isinstance(found, Pages)
    return found.count, [Image.open(io.BytesIO(each)).size for each in found.pictures]


def test_a_scan_s_first_pages_are_pictures_as_the_model_was_trained_on() -> None:
    assert sizes(pages(scan(pages=3), most=2)) == (3, [(1089, 1540), (1089, 1540)])
    assert sizes(pages(scan(size=(300, 200)))) == (1, [(400, 267)])


def test_a_scan_is_pictured_from_any_of_its_pages_on_for_as_many_pages_as_asked() -> None:
    raw = scan_sized([(300, 200), (200, 300), (400, 100), (100, 400)])
    _, whole = sizes(pages(raw))
    assert len(set(whole)) == 4
    assert sizes(pages(raw, first=1, most=2)) == (4, whole[1:3])
    assert sizes(pages(raw, first=3, most=5)) == (4, whole[3:])
    assert sizes(pages(raw, first=4, most=2)) == (4, [])


def test_a_pdf_that_cannot_be_opened_is_unpictured_saying_why() -> None:
    assert pages(b"%PDF-1.4 the rest is missing") == Unpictured("Failed to load document (PDFium: Data format error).")


def test_a_pdf_with_a_page_that_cannot_be_loaded_is_unpictured_saying_why() -> None:
    assert sizes(pages(blank_pdf([(595, 842), (1, 800)]))) == (2, [(1089, 1540), (2, 1540)])
    assert pages(blank_pdf(missing=1)) == Unpictured("Failed to load page.")


def test_a_page_sent_to_be_read_is_one_as_pictured_here_a_png_no_longer_than_the_longest_side() -> None:
    found = pages(blank_pdf([A5_IN_POINTS, (398, 597), (629, 630)]))
    assert isinstance(found, Pages)
    assert [Image.open(io.BytesIO(each)).size for each in found.pictures] == [(1086, 1540), (1027, 1540), (1538, 1540)]
    assert [fits_a_page(each) for each in found.pictures] == [True] * 3
    assert [fits_a_page(picture(size)) for size in ((LONGEST, 2), (2, LONGEST), (1, 1))] == [True] * 3
    assert [fits_a_page(picture(size)) for size in ((LONGEST + 1, 2), (2, LONGEST + 1))] == [False] * 2


PAGE = picture((40, 40))
RGB = bytes([8, 2, 0, 0, 0])


def header(width: int, height: int, tail: bytes = RGB) -> bytes:
    return width.to_bytes(4) + height.to_bytes(4) + tail


@pytest.mark.parametrize(
    "sent",
    [
        b"",
        b"not a picture",
        picture((10, 10), "JPEG"),
        picture((10, 10), "BMP"),
        PAGE[:60],
        PAGE + b"more",
        text_first(PAGE),
        corrupted(PAGE),
        with_data(PAGE, b"not deflated"),
        with_data(PAGE, b""),
        with_data(PAGE, zlib.compress(bytes(10))),
        with_chunk(PAGE, b"IHDR", header(12_000, 12_000)),
        with_chunk(PAGE, b"tEXt", b"key"),
        with_chunk(PAGE, b"zTXt", b"key" + bytes(2) + zlib.compress(bytes(2 << 20))),
        with_chunk(PAGE, b"pHYs", bytes(3)),
        with_header(PAGE, header(40, 40, bytes([8, 2, 0, 0, 1]))),
        with_header(PAGE, header(40, 40, bytes([16, 2, 0, 0, 0]))),
        with_header(PAGE, header(40, 40)[:12]),
        with_header(PAGE, header(0, 40)),
        picture((10, 10), mode="RGBA"),
        picture((10, 10), mode="L"),
        picture((10, 10), mode="P"),
        picture((10, 10), mode="1"),
        png_of([*chunks_of(PAGE)[:-1], (b"IEND", b"x")]),
        png_of([*chunks_of(PAGE), (b"IDAT", b"")]),
        split_data(PAGE, MOST_CHUNKS - 1),
        png_of([]),
        png_of([*chunks_of(PAGE)[:-1], (b"IDAT", b"")]),
        PAGE[: PAGE.index(b"IEND") - 8] + bytes(4) + PAGE[PAGE.index(b"IEND") - 4 :],
        split_data(PAGE, MOST_CHUNKS - 2) + PAGE[PAGE.index(b"IEND") - 4 :],
        png_of(chunks_of(PAGE)[:1]),
        png_of([chunks_of(PAGE)[0], chunks_of(PAGE)[-1]]),
    ],
)
def test_anything_but_an_8_bit_rgb_png_of_header_data_and_end_alone_whole_and_unbroken_is_no_page(sent: bytes) -> None:
    assert not fits_a_page(sent)


def test_a_page_may_hold_its_data_in_as_many_chunks_as_a_page_needs() -> None:
    assert (fits_a_page(split_data(PAGE, MOST_CHUNKS - 2)), MOST_CHUNKS) == (True, 1 << 10)
