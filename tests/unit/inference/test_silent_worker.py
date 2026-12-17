import json
import threading
from importlib.metadata import version
from pathlib import Path

import pytest

from sift.api.errors import ModelUnavailableError
from sift.api.serving import MachineAddress
from sift.inference.remote import MOST_TEXTS, Remote
from sift.inference.worker_ocr import remote_ocr
from sift.interfaces.server.keys import worker_key
from sift.remote.pinned import REACH_REMEDY, Waits
from sift.remote.pulses import Pulses
from tests.serving import VERSION
from tests.unit.inference.test_pinned import ABOUT, EMBEDDER
from tests.waits import joined, missed_twice_later
from tests.workers import LOOPBACK, Canning, Trickle, canned, nobody_listens


def _missed_twice(address: MachineAddress) -> Pulses:
    pulses = Pulses()
    pulses.missed(address.address, "timed out")
    pulses.missed(address.address, "timed out")
    return pulses


def test_a_worker_that_missed_its_last_two_pings_is_not_asked_and_says_why(tmp_path: Path) -> None:
    key = worker_key(tmp_path)
    worker = MachineAddress(LOOPBACK, nobody_listens(), key.token, key.pin)
    remote = Remote(worker, version("sift-rag"), silence=_missed_twice(worker).silence)
    with pytest.raises(ModelUnavailableError) as refused:
        remote.encode(["robot"], query=True)
    said = f"worker {worker.address} has not answered the last 2 pings: timed out"
    assert (refused.value.message, refused.value.remedy) == (said, REACH_REMEDY)


def test_scans_are_not_sent_to_a_worker_that_missed_its_last_two_pings_and_it_is_said_why(tmp_path: Path) -> None:
    key = worker_key(tmp_path)
    worker = MachineAddress(LOOPBACK, nobody_listens(), key.token, key.pin)
    reader = remote_ocr(worker, _missed_twice(worker).silence)
    try:
        with pytest.raises(ModelUnavailableError) as refused:
            reader.pages_text([b"page"])
    finally:
        reader.close()
    said = f"worker {worker.address} has not answered the last 2 pings: timed out"
    assert (refused.value.message, refused.value.remedy) == (said, REACH_REMEDY)


def test_a_request_waiting_on_a_worker_is_given_up_once_its_pings_find_it_gone(tmp_path: Path) -> None:
    held, pulses = threading.Event(), Pulses()
    answers = {"/": (200, json.dumps(ABOUT).encode()), "/embed": (200, b"")}
    with canned(worker_key(tmp_path), answers, EMBEDDER, Canning(held={"/embed": held})) as worker:
        remote = Remote(worker, VERSION, silence=pulses.silence)
        _ = remote.name
        gone = threading.Thread(target=missed_twice_later, args=(pulses, worker.address))
        gone.start()
        try:
            with pytest.raises(ModelUnavailableError) as refused:
                remote.encode(["robot"], query=True)
        finally:
            held.set()
            joined(gone)
            remote.close()
    said = f"worker {worker.address} has not answered the last 2 pings: timed out"
    assert (refused.value.message, refused.value.remedy) == (said, REACH_REMEDY)


def test_an_upload_to_a_worker_that_stops_reading_is_given_up_once_its_pings_find_it_gone(tmp_path: Path) -> None:
    stopped, pulses = threading.Event(), Pulses()
    answers = {"/": (200, json.dumps(ABOUT).encode()), "/embed": (200, b"")}
    with canned(worker_key(tmp_path), answers, EMBEDDER, Canning(trickled=Trickle(stopped, 60, asking=True))) as worker:
        remote = Remote(worker, VERSION, waits=Waits(answer=60), silence=pulses.silence)
        _ = remote.name
        gone = threading.Thread(target=missed_twice_later, args=(pulses, worker.address))
        gone.start()
        try:
            with pytest.raises(ModelUnavailableError) as refused:
                remote.encode(["x" * 100_000] * MOST_TEXTS, query=False)
        finally:
            stopped.set()
            joined(gone)
            remote.close()
    said = f"worker {worker.address} has not answered the last 2 pings: timed out"
    assert (refused.value.message, refused.value.remedy) == (said, REACH_REMEDY)
