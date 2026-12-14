import base64
import json
import re
import threading
from collections.abc import Generator
from importlib.metadata import version
from itertools import pairwise
from pathlib import Path

import pytest
from hypothesis import given
from hypothesis import strategies as st

from sift.api.errors import ModelUnavailableError
from sift.api.serving import MachineAddress
from sift.domain.text.embedding import RECIPE
from sift.inference.hub import OCR_MODEL
from sift.inference.loading import PageFailedError
from sift.inference.remote import FAILED_REMEDY, MOST_WORKER_BODY
from sift.inference.worker_ocr import OCR_ANSWER_SECONDS, RemoteOcr, remote_ocr, requests_of
from sift.interfaces.server.keys import worker_key
from sift.remote.pinned import ANSWER_SECONDS, REACH_REMEDY, WAITS, Waits
from sift.settings import Settings
from tests.models import Hashed
from tests.scans import picture
from tests.serving import VERSION
from tests.workers import LOOPBACK, Canning, FakePages, canned, nobody_listens, working

ABOUT = {"version": VERSION, "model": "an/embedder", "width": 4, "recipe": RECIPE, "ocr": "workers/ocr-model"}
FIRST, SECOND = picture((40, 60)), picture((60, 40))


def unreached() -> MachineAddress:
    return MachineAddress(LOOPBACK, nobody_listens(), "t", "p")


def encoded(*pictures: bytes) -> list[str]:
    return [base64.b64encode(each).decode() for each in pictures]


@pytest.fixture
def reader(lent_settings: Settings) -> Generator[tuple[RemoteOcr, FakePages]]:
    pages = FakePages(pages_a_request=2)
    with working(lent_settings, Hashed(), pages=pages) as worker:
        made = RemoteOcr(worker.address, VERSION)
        try:
            yield made, pages
        finally:
            made.close()


def test_pages_are_read_on_the_worker_as_many_at_once_as_it_takes_in_order_with_the_model_it_names(
    reader: tuple[RemoteOcr, FakePages],
) -> None:
    remote, pages = reader
    assert (remote.model, remote.pages_at_once) == (OCR_MODEL, 2)
    texts = [f"read {len(FIRST)} bytes", f"read {len(SECOND)} bytes", f"read {len(FIRST)} bytes"]
    assert remote.pages_text([FIRST, SECOND, FIRST]) == texts
    assert (remote.pages_text([]), pages.read, pages.batches) == ([], [FIRST, SECOND, FIRST], [2, 1])


def test_pages_are_sent_in_requests_the_worker_s_body_limit_holds(lent_settings: Settings) -> None:
    pages = FakePages(pages_a_request=32)
    most = len(json.dumps({"pictures": encoded(FIRST, SECOND)}))
    with working(lent_settings, Hashed(), pages=pages) as worker:
        remote = RemoteOcr(worker.address, VERSION, most_body=most)
        try:
            assert len(remote.pages_text([FIRST, SECOND, FIRST, SECOND, FIRST])) == 5
            remote.most_body = most - 1
            assert len(remote.pages_text([FIRST, SECOND])) == 2
        finally:
            remote.close()
    assert pages.batches == [2, 2, 1, 1, 1]
    assert MOST_WORKER_BODY == 32 << 20


@given(
    st.lists(st.text("AB", min_size=1, max_size=40), max_size=30),
    st.integers(1, 6),
    st.integers(0, 200),
)
def test_requests_keep_the_pages_in_order_each_within_both_limits_unless_one_page_alone_is_larger(
    pictures: list[str], most_pages: int, most_bytes: int
) -> None:
    requests = requests_of(pictures, most_pages, most_bytes)
    assert [each for request in requests for each in request] == pictures
    assert all(0 < len(request) <= most_pages for request in requests)
    sizes = [len(json.dumps({"pictures": request})) for request in requests]
    assert all(size <= most_bytes or len(request) == 1 for size, request in zip(sizes, requests, strict=True))
    fuller = pairwise(requests)
    assert all(
        len(request) == most_pages or len(json.dumps({"pictures": [*request, after[0]]})) > most_bytes
        for request, after in fuller
    )


def test_a_worker_of_an_older_sift_that_names_no_count_is_sent_one_page_a_request(tmp_path: Path) -> None:
    heard = list[bytes]()
    answers = {"/": (200, json.dumps(ABOUT).encode()), "/ocr": (200, b'{"text": "a page"}')}
    with canned(worker_key(tmp_path), answers, how=Canning(heard=heard)) as address:
        remote = RemoteOcr(address, VERSION)
        assert (remote.pages_text([FIRST, SECOND]), remote.pages_at_once) == (["a page", "a page"], 1)
        remote.close()
    sent = [json.loads(each) for each in heard if each]
    assert sent == [{"picture": each} for each in encoded(FIRST, SECOND)]


@pytest.mark.parametrize("count", [0, -1, "8", True, 1.5, None])
def test_a_worker_naming_no_usable_count_of_pages_at_once_is_refused(tmp_path: Path, count: object) -> None:
    with canned(worker_key(tmp_path), {"/": (200, json.dumps({**ABOUT, "ocr_pages": count}).encode())}) as address:
        remote = RemoteOcr(address, VERSION)
        told = f"worker {address.address} answered no count of the pages it reads at once: not what this sift asked"
        with pytest.raises(ModelUnavailableError, match=re.escape(told)):
            remote.pages_text([FIRST])
        remote.close()


@pytest.mark.parametrize(
    "answer",
    [
        b'{"texts": ["one"]}',
        b'{"texts": ["one", 2]}',
        b'{"texts": ["one", 2, "two"]}',
        b'{"texts": "one two"}',
        b'{"text": "one"}',
        b"[]",
        b"no",
    ],
)
def test_an_answer_without_a_text_for_each_page_sent_is_refused(tmp_path: Path, answer: bytes) -> None:
    answers = {"/": (200, json.dumps({**ABOUT, "ocr_pages": 2}).encode()), "/ocr": (200, answer)}
    with canned(worker_key(tmp_path), answers) as address:
        remote = RemoteOcr(address, VERSION)
        told = f"worker {address.address} answered no text of each page: not what this sift asked it for"
        with pytest.raises(ModelUnavailableError, match=re.escape(told)):
            remote.pages_text([FIRST, SECOND])
        remote.close()


def test_a_page_the_worker_cannot_read_now_fails_with_the_worker_s_reason(lent_settings: Settings) -> None:
    busy = FakePages(unavailable=ModelUnavailableError("too little GPU memory", "try again later"))
    with working(lent_settings, Hashed(), pages=busy) as worker:
        remote = RemoteOcr(worker.address, VERSION)
        with pytest.raises(ModelUnavailableError) as failed:
            remote.pages_text([FIRST])
        remote.close()
    told = f"worker {worker.address.address} answered 503: too little GPU memory; try again later"
    assert (failed.value.message, failed.value.remedy) == (told, FAILED_REMEDY)
    assert not isinstance(failed.value, PageFailedError)


@pytest.mark.parametrize("status, page", [(400, True), (500, True), (502, False), (503, False), (404, False)])
def test_a_page_the_worker_refuses_or_fails_on_fails_that_page_alone_and_any_other_answer_the_worker(
    tmp_path: Path, status: int, *, page: bool
) -> None:
    answers = {"/": (200, json.dumps(ABOUT).encode()), "/ocr": (status, b"no")}
    with canned(worker_key(tmp_path), answers) as address:
        remote = RemoteOcr(address, VERSION)
        with pytest.raises(ModelUnavailableError) as failed:
            remote.pages_text([FIRST])
        remote.close()
    told = f"worker {address.address} answered {status}: no"
    assert (failed.value.message, failed.value.remedy, isinstance(failed.value, PageFailedError)) == (
        told,
        FAILED_REMEDY,
        page,
    )


def test_the_worker_is_asked_its_model_with_the_wait_of_a_question_not_of_a_page(tmp_path: Path) -> None:
    held = threading.Event()
    with canned(
        worker_key(tmp_path), {"/": (200, json.dumps(ABOUT).encode())}, how=Canning(held={"/": held})
    ) as address:
        remote = RemoteOcr(address, VERSION, info_waits=Waits(connect=5, answer=1))
        try:
            with pytest.raises(ModelUnavailableError, match=r"is unreachable or failed: .*timed out"):
                _ = remote.model
        finally:
            held.set()
            remote.close()
    assert RemoteOcr(address, VERSION).info_waits == WAITS


@pytest.mark.parametrize("about", [{**ABOUT, "ocr": None}, {**ABOUT, "ocr": ""}, {**ABOUT, "ocr": 1}])
def test_a_worker_naming_no_ocr_model_is_refused(tmp_path: Path, about: dict[str, object]) -> None:
    with canned(worker_key(tmp_path), {"/": (200, json.dumps(about).encode())}) as address:
        remote = RemoteOcr(address, VERSION)
        told = f"worker {address.address} answered no OCR model: not what this sift asked it for"
        with pytest.raises(ModelUnavailableError, match=re.escape(told)):
            _ = remote.model
        remote.close()


def test_the_worker_is_asked_its_ocr_model_once(tmp_path: Path) -> None:
    answers = {"/": (200, json.dumps(ABOUT).encode())}
    with canned(worker_key(tmp_path), answers) as address:
        remote = RemoteOcr(address, VERSION)
        first = remote.model
        answers["/"] = (500, b"gone")
        assert (first, remote.model) == ("workers/ocr-model", "workers/ocr-model")
        remote.close()


def test_a_worker_running_another_sift_is_refused(tmp_path: Path) -> None:
    about = json.dumps({**ABOUT, "version": "0.1.0"}).encode()
    with canned(worker_key(tmp_path), {"/": (200, about)}) as address:
        remote = RemoteOcr(address, VERSION)
        with pytest.raises(ModelUnavailableError, match=re.escape(f"runs sift 0.1.0, this machine sift {VERSION}")):
            _ = remote.model
        remote.close()


@pytest.mark.parametrize(
    "answer", [b"not json", b"[]", b'["text"]', b"{}", b'{"text": 1}', b'{"text": null}', b'{"text": "a \\ud800 b"}']
)
def test_an_answer_without_the_text_of_the_page_is_refused(tmp_path: Path, answer: bytes) -> None:
    answers = {"/": (200, json.dumps(ABOUT).encode()), "/ocr": (200, answer)}
    with canned(worker_key(tmp_path), answers) as address:
        remote = RemoteOcr(address, VERSION)
        told = f"worker {address.address} answered no text of the page: not what this sift asked it for"
        with pytest.raises(ModelUnavailableError, match=re.escape(told)):
            remote.pages_text([FIRST])
        remote.close()


def test_a_worker_out_of_reach_says_how_to_reach_it() -> None:
    remote = RemoteOcr(unreached(), VERSION, waits=Waits(connect=5, answer=5))
    with pytest.raises(ModelUnavailableError) as refused:
        _ = remote.model
    remote.close()
    assert refused.value.message.startswith(f"worker https://{LOOPBACK}:")
    assert refused.value.remedy == REACH_REMEDY
    assert REACH_REMEDY.endswith("or unset SIFT_WORKER")


def test_a_page_may_take_the_worker_longer_than_vectors_and_the_reader_runs_this_sift() -> None:
    made = remote_ocr(unreached())
    assert (made.waits, made.release) == (Waits(answer=OCR_ANSWER_SECONDS), version("sift-rag"))
    assert OCR_ANSWER_SECONDS > ANSWER_SECONDS
