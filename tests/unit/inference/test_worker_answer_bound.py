import re
from pathlib import Path

import pytest

from sift.api.errors import ModelUnavailableError
from sift.domain.codec.codes import MOST_BITS
from sift.inference.remote import EMBED, MOST_TEXTS, MOST_WORKER_ANSWER_BYTES, MOST_WORKER_BODY, WorkerLine
from sift.interfaces.server.keys import worker_key
from tests.workers import canned


def test_the_most_a_worker_may_say_holds_the_most_vectors_a_request_asks_for_and_more() -> None:
    assert MOST_WORKER_ANSWER_BYTES >= MOST_TEXTS * MOST_BITS * 2
    assert MOST_WORKER_ANSWER_BYTES > MOST_WORKER_BODY


def test_an_answer_longer_than_the_most_a_worker_may_say_is_refused_not_read_whole(tmp_path: Path) -> None:
    answers = {EMBED: (200, b"x" * 101)}
    with canned(worker_key(tmp_path), answers) as address:
        line = WorkerLine(address, most_answer=100)
        with pytest.raises(
            ModelUnavailableError, match=re.escape(f"worker {address.address} answered more than 100 bytes")
        ):
            line.asked(EMBED, {"texts": ["a"], "query": False})
        answers[EMBED] = (200, b"x" * 100)
        assert line.asked(EMBED, {"texts": ["a"], "query": False}).data == b"x" * 100
        line.close()
