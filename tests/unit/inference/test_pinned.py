import itertools
import json
import threading
from functools import partial
from pathlib import Path

import pytest

from sift.api.errors import ModelUnavailableError
from sift.domain.text.embedding import RECIPE
from sift.inference.remote import MODEL_HEADER, MOST_TEXTS, Remote
from sift.interfaces.server.keys import worker_key
from sift.remote.pinned import Waits
from tests.serving import VERSION
from tests.workers import Canning, Trickle, canned

ABOUT = {"version": VERSION, "model": "an/embedder", "width": 4, "recipe": RECIPE}
EMBEDDER = {MODEL_HEADER: "an%2Fembedder"}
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
