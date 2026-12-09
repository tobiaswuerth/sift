import io
import zlib

import pytest
from PIL import Image

from sift.domain.text.scans import LONGEST
from sift.ingest.pages import fits_a_page, pages
from sift.ingest.pictured import Pages, Unpictured
from tests.scans import blank_pdf, corrupted, picture, scan, text_first, with_data

A5_IN_POINTS = (419.53, 595.28)


def sizes(found: Pages | Unpictured) -> tuple[int, list[tuple[int, int]]]:
    assert isinstance(found, Pages)
    return found.count, [Image.open(io.BytesIO(each)).size for each in found.pictures]


def test_a_scan_s_first_pages_are_pictures_as_the_model_was_trained_on() -> None:
    assert sizes(pages(scan(pages=3), most=2)) == (3, [(1089, 1540), (1089, 1540)])
    assert sizes(pages(scan(size=(300, 200)))) == (1, [(400, 267)])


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


@pytest.mark.parametrize(
    "sent",
    [
        b"",
        b"not a picture",
        picture((10, 10), "JPEG"),
        picture((10, 10), "BMP"),
        picture((40, 40))[:60],
        text_first(picture((40, 40))),
        corrupted(picture((40, 40))),
        with_data(picture((40, 40)), b"not deflated"),
        with_data(picture((40, 40)), b""),
        with_data(picture((40, 40)), zlib.compress(bytes(10))),
    ],
)
def test_anything_else_is_no_page_a_png_not_led_by_its_header_or_one_that_fails_its_checksums_included(
    sent: bytes,
) -> None:
    assert not fits_a_page(sent)
