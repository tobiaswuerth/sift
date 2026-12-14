import base64
import json
import threading
from collections.abc import Generator

import pytest

from sift.api.errors import ModelUnavailableError
from sift.domain.text.scans import LONGEST
from sift.interfaces.worker.app import NOT_A_PAGE, OCR_SHAPE
from sift.settings import Settings
from tests.models import Hashed
from tests.scans import picture, with_data
from tests.waits import joined
from tests.workers import FakePages, LiveWorker, asked, working

PAGE, OTHER = picture((40, 60)), picture((60, 40))


def sent(page: bytes) -> dict[str, str]:
    return {"picture": base64.b64encode(page).decode()}


def sent_together(*pages: bytes) -> dict[str, list[str]]:
    return {"pictures": [base64.b64encode(page).decode() for page in pages]}


def being_read(worker: LiveWorker, answers: list[tuple[int, bytes]]) -> threading.Thread:
    reading = threading.Thread(target=lambda: answers.append(asked(worker, "POST", "/ocr", sent(PAGE))))
    reading.start()
    return reading


@pytest.fixture
def pages() -> FakePages:
    return FakePages()


@pytest.fixture
def worker(settings: Settings, pages: FakePages) -> Generator[LiveWorker]:
    with working(settings, Hashed(), pages=pages) as live:
        yield live


def test_the_worker_reads_a_page_on_a_thread_of_its_own(worker: LiveWorker, pages: FakePages) -> None:
    status, said = asked(worker, "POST", "/ocr", sent(PAGE))
    assert (status, json.loads(said)) == (200, {"text": f"read {len(PAGE)} bytes"})
    assert (pages.read, pages.threads) == ([PAGE], ["sift-ocr_0"])


def test_the_worker_reads_the_pages_of_one_request_together_and_answers_their_texts_in_order(
    worker: LiveWorker, pages: FakePages
) -> None:
    status, said = asked(worker, "POST", "/ocr", sent_together(PAGE, OTHER, PAGE))
    texts = [f"read {len(PAGE)} bytes", f"read {len(OTHER)} bytes", f"read {len(PAGE)} bytes"]
    assert (status, json.loads(said)) == (200, {"texts": texts})
    assert (pages.read, pages.batches) == ([PAGE, OTHER, PAGE], [3])


def test_the_worker_refuses_more_pages_at_once_than_it_says_it_takes(worker: LiveWorker, pages: FakePages) -> None:
    assert asked(worker, "POST", "/ocr", sent_together(*[PAGE] * 4)) == (413, b"send at most 3 pages at a time, not 4")
    assert pages.read == []


def test_a_request_with_one_picture_that_is_no_page_is_refused_whole(worker: LiveWorker, pages: FakePages) -> None:
    assert asked(worker, "POST", "/ocr", sent_together(PAGE, b"not a picture")) == (400, NOT_A_PAGE.encode())
    assert pages.read == []


@pytest.mark.parametrize(
    "body",
    [
        b"{}",
        b'{"picture": 1}',
        b'{"picture": ["a"]}',
        b'{"picture": "not base64!"}',
        b'{"picture": "YQ"}',
        json.dumps({"picture": "iVBO*" + base64.b64encode(PAGE).decode()[4:]}).encode(),
        b"not json",
        b"[]",
        b'{"pictures": []}',
        b'{"pictures": "YWJj"}',
        b'{"pictures": [1]}',
        b'{"pictures": ["not base64!"]}',
        b'{"pictures": null}',
        json.dumps({"pictures": [sent(PAGE)["picture"], 1]}).encode(),
        json.dumps({**sent(PAGE), **sent_together(PAGE)}).encode(),
    ],
)
def test_the_worker_refuses_a_request_to_read_of_another_shape_saying_which_it_takes(
    worker: LiveWorker, pages: FakePages, body: bytes
) -> None:
    assert asked(worker, "POST", "/ocr", body) == (400, OCR_SHAPE.encode())
    assert OCR_SHAPE == 'send {"pictures": ["<each page as a PNG, in base64>", ...]}'
    assert pages.read == []


@pytest.mark.parametrize(
    "page",
    [b"", b"not a picture", picture((10, 10), "JPEG"), picture((LONGEST + 1, 10)), PAGE[:60], with_data(PAGE, b"x")],
)
def test_the_worker_reads_only_pages_as_a_sift_pictures_them(worker: LiveWorker, pages: FakePages, page: bytes) -> None:
    assert asked(worker, "POST", "/ocr", sent(page)) == (400, NOT_A_PAGE.encode())
    assert f"send each page as an 8-bit RGB PNG at most {LONGEST:,} pixels a side, as sift pictures it" == NOT_A_PAGE
    assert pages.read == []


def test_a_worker_that_cannot_read_now_says_why_and_what_to_do(settings: Settings) -> None:
    unavailable = ModelUnavailableError("too little of the GPU's memory is free now", "try again later")
    with working(settings, Hashed(), pages=FakePages(unavailable=unavailable)) as worker:
        status, said = asked(worker, "POST", "/ocr", sent(PAGE))
    assert (status, said.decode()) == (503, "too little of the GPU's memory is free now; try again later")


def test_a_page_being_read_keeps_no_text_waiting_to_be_embedded(settings: Settings) -> None:
    pages = FakePages(hold=threading.Event())
    answers: list[tuple[int, bytes]] = []
    with working(settings, Hashed(), pages=pages) as worker:
        reading = being_read(worker, answers)
        try:
            assert pages.started.wait(30), "the worker did not start reading within 30 s"
            assert asked(worker, "POST", "/embed", {"texts": ["brush strokes"]})[0] == 200
            assert answers == []
        finally:
            assert pages.hold is not None
            pages.hold.set()
            joined(reading, 30)
    assert [status for status, _ in answers] == [200]


def test_a_picture_that_is_no_page_is_refused_at_once_while_a_page_is_being_read(settings: Settings) -> None:
    pages = FakePages(hold=threading.Event())
    answers: list[tuple[int, bytes]] = []
    with working(settings, Hashed(), pages=pages) as worker:
        reading = being_read(worker, answers)
        try:
            assert pages.started.wait(30), "the worker did not start reading within 30 s"
            assert asked(worker, "POST", "/ocr", sent(b"not a picture")) == (400, NOT_A_PAGE.encode())
            assert answers == []
        finally:
            assert pages.hold is not None
            pages.hold.set()
            joined(reading, 30)
    assert [status for status, _ in answers] == [200]
