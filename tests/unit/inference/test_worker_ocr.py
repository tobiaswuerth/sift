import json
import re
import threading
from collections.abc import Generator
from importlib.metadata import version
from pathlib import Path

import pytest

from sift.api.errors import ModelUnavailableError
from sift.api.serving import MachineAddress
from sift.domain.text.embedding import RECIPE
from sift.inference.hub import OCR_MODEL
from sift.inference.loading import PageFailedError
from sift.inference.remote import FAILED_REMEDY
from sift.inference.worker_ocr import OCR_ANSWER_SECONDS, RemoteOcr, remote_ocr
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


@pytest.fixture
def reader(lent_settings: Settings) -> Generator[tuple[RemoteOcr, FakePages]]:
    pages = FakePages()
    with working(lent_settings, Hashed(), pages=pages) as worker:
        made = RemoteOcr(worker.address, VERSION)
        try:
            yield made, pages
        finally:
            made.close()


def test_pages_are_read_on_the_worker_one_by_one_in_order_with_the_model_it_names(
    reader: tuple[RemoteOcr, FakePages],
) -> None:
    remote, pages = reader
    assert remote.model == OCR_MODEL
    assert remote.pages_text([FIRST, SECOND]) == [f"read {len(FIRST)} bytes", f"read {len(SECOND)} bytes"]
    assert (remote.pages_text([]), pages.read) == ([], [FIRST, SECOND])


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
