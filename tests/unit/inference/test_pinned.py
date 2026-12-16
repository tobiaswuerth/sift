import itertools
import json
import threading
from functools import partial
from pathlib import Path

import numpy as np
import pytest

from sift.api.errors import ModelUnavailableError
from sift.domain.text.embedding import RECIPE
from sift.inference.remote import MODEL_HEADER, MOST_TEXTS, Remote
from sift.interfaces.server.keys import worker_key
from sift.remote.pinned import Waits
from tests.serving import VERSION
from tests.waits import joined, until
from tests.workers import Canning, Trickle, canned

ABOUT = {"version": VERSION, "model": "an/embedder", "width": 4, "recipe": RECIPE}
EMBEDDER = {MODEL_HEADER: "an%2Fembedder"}
ASKED_BEFORE_THE_UPLOAD = 2
TIMED_OUT = r"unreachable or failed: The (read|write) operation timed out"


@pytest.mark.parametrize("every", [0.1, 0.001])
def test_a_worker_that_trickles_its_answer_is_waited_on_no_longer_than_one_answer_may_take(
    tmp_path: Path, every: float
) -> None:
    stopped = threading.Event()
    with canned(worker_key(tmp_path), {}, how=Canning(trickled=Trickle(stopped, every))) as address:
        remote = Remote(address, VERSION, waits=Waits(connect=5, answer=1))
        try:
            with pytest.raises(ModelUnavailableError, match="unreachable or failed: The read operation timed out"):
                _ = remote.name
        finally:
            stopped.set()
            remote.close()


def test_a_worker_that_takes_its_request_slowly_is_waited_on_no_longer_than_one_exchange_may_take(
    tmp_path: Path,
) -> None:
    stopped = threading.Event()
    answers = {"/": (200, json.dumps(ABOUT).encode()), "/embed": (200, b"")}
    with canned(
        worker_key(tmp_path), answers, EMBEDDER, Canning(trickled=Trickle(stopped, 0.01, asking=True))
    ) as address:
        remote = Remote(address, VERSION, waits=Waits(connect=5, answer=1))
        try:
            with pytest.raises(ModelUnavailableError, match=TIMED_OUT):
                remote.encode(["x" * 100_000] * MOST_TEXTS, query=False)
        finally:
            stopped.set()
            remote.close()


def test_an_exchange_past_its_deadline_reads_no_more(tmp_path: Path) -> None:
    ticks = itertools.chain([0.0], itertools.repeat(1.5))
    with canned(worker_key(tmp_path), {"/": (200, json.dumps(ABOUT).encode())}) as address:
        remote = Remote(address, VERSION, waits=Waits(connect=5, answer=1, clock=partial(next, ticks)))
        with pytest.raises(ModelUnavailableError, match=TIMED_OUT):
            _ = remote.name
        remote.close()


def test_an_upload_to_a_worker_that_stalls_and_reads_on_arrives_whole(tmp_path: Path) -> None:
    stopped, asked, heard = threading.Event(), list[str](), list[bytes]()
    texts = [f"{at:05d}" + "x" * 100_000 for at in range(MOST_TEXTS)]
    vectors = np.zeros((MOST_TEXTS, 4), np.float16)
    answers = {"/": (200, json.dumps(ABOUT).encode()), "/embed": (200, vectors.tobytes())}
    how = Canning(trickled=Trickle(stopped, 60, asking=True), heard=heard)
    with canned(worker_key(tmp_path), answers, EMBEDDER, how) as address:
        remote = Remote(address, VERSION, waits=Waits(answer=60), silence=asked.append)
        _ = remote.name
        resumed = threading.Thread(target=_resumed_after_stalls, args=(stopped, asked))
        resumed.start()
        try:
            assert remote.encode(texts, query=False).shape == (MOST_TEXTS, 4)
        finally:
            stopped.set()
            joined(resumed)
            remote.close()
    assert [json.loads(each) for each in heard] == [{"texts": texts, "query": False}]


def _resumed_after_stalls(stopped: threading.Event, asked: list[str]) -> None:
    assert until(lambda: len(asked) >= ASKED_BEFORE_THE_UPLOAD + 2)
    stopped.set()
