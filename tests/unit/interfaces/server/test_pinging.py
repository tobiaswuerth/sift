import dataclasses
import logging
import threading
from collections.abc import Callable
from pathlib import Path

import pytest

from sift.api.collections import AddCollection, Audience
from sift.api.errors import ModelUnavailableError
from sift.api.serving import MachineAddress
from sift.api.wire import CONTRACT, CONTRACT_HEADER, contract_text
from sift.app.collections import add
from sift.interfaces.acts.indexing import readers_of
from sift.interfaces.server.app import acting_of
from sift.interfaces.server.bodies import LOGGER
from sift.interfaces.server.keys import worker_key
from sift.interfaces.server.pings import UNPINGED, pinged_once, pinged_until, pinging
from sift.interfaces.server.serving import SERVE, WORKERS, HomeServer
from sift.remote.pings import HOME_PING
from sift.remote.pulses import Pulses
from sift.settings import Settings
from sift.storage.connections import keep_connection
from sift.storage.store_files import CATALOG
from tests.files import write
from tests.homes import indexed, quiet
from tests.serving import asked, last, running, shared_asked
from tests.waits import until
from tests.workers import LOOPBACK, Canning, canned, nobody_listens

QUICKLY = dataclasses.replace(SERVE, ping_every=0.01)
PINGS = "has not answered the last"
SPOKEN = {CONTRACT_HEADER: contract_text(CONTRACT)}
LISTED = b'{"answer": {"collections": []}}\n'


def _answer(server: HomeServer, name: str, body: object) -> str:
    return str(asked(server, name, body)[1])


def test_a_home_answers_a_ping_with_its_key_alone_and_does_not_count_it_as_activity(settings: Settings) -> None:
    ticks = [0.0]
    with running(settings, how=dataclasses.replace(SERVE, clock=lambda: ticks[0]), host=LOOPBACK) as server:
        ticks[0] = 50.0
        statuses = (
            shared_asked(server, "ping", None)[0],
            shared_asked(server, "ping", None, authorization="Bearer x")[0],
        )
        assert (statuses, server.serving.activity.idle_for()) == ((204, 401), 50.0)


def test_a_home_answers_a_ping_while_every_one_of_its_search_threads_is_busy(settings: Settings) -> None:
    with running(settings, host=LOOPBACK) as server:
        busy = threading.Event()
        held = [server.serving.pool.submit(busy.wait, 30) for _ in range(WORKERS)]
        try:
            status = shared_asked(server, "ping", None)[0]
        finally:
            busy.set()
        assert (status, [each.result(30) for each in held]) == (204, [True] * WORKERS)


def test_a_home_leaves_out_at_once_a_machine_that_missed_its_last_two_pings_and_asks_it_again_once_connected_anew(
    settings: Settings, tmp_path: Path
) -> None:
    write(tmp_path / "notes" / "robots.md", "# Robots\n\nA robot vacuum broke.\n")
    add(settings.home, AddCollection(str(tmp_path / "notes")))
    indexed(settings.home)
    key = worker_key(tmp_path / "laptop")
    with canned(key, {"/api/shared": (200, LISTED)}, SPOKEN) as machine:
        address = f"https://{key.key}@{LOOPBACK}:{machine.port}"
        keep_connection(settings.home, "laptop", address)
        with running(settings, how=QUICKLY) as server:
            assert until(lambda: PINGS in _answer(server, "search", {"query": "robot"}))
            assert "robots.md" in _answer(server, "search", {"query": "robot"})
            asked(server, "disconnect", {"name": "laptop"})
            said = last(asked(server, "connect", {"name": "laptop", "address": address})[1], "answer")
    assert said == {"name": "laptop", "url": machine.address, "collections": []}


def _refused_as_silent(settings: Settings, tmp_path: Path, ask: Callable[[HomeServer], object]) -> None:
    key = worker_key(tmp_path / "worker")
    worker = MachineAddress(LOOPBACK, nobody_listens(), key.token, key.pin)

    def refused(server: HomeServer) -> str:
        try:
            ask(server)
        except ModelUnavailableError as error:
            return error.message
        return ""

    with running(dataclasses.replace(settings, worker=worker), how=QUICKLY) as server:
        assert until(lambda: f"worker {worker.address} {PINGS} " in refused(server))


def _embedded(server: HomeServer) -> object:
    return server.serving.models.encode(["robot"], query=True)


def _scanned(server: HomeServer) -> object:
    reader = readers_of(acting_of(server.serving, quiet, Audience.PEOPLE)).scanning.worker
    assert reader is not None
    pages = reader()
    try:
        return pages.pages_text([b"page"])
    finally:
        pages.close()


def test_a_home_whose_worker_missed_its_last_two_pings_refuses_work_for_its_models_at_once(
    settings: Settings, tmp_path: Path
) -> None:
    _refused_as_silent(settings, tmp_path, _embedded)


def test_a_home_whose_worker_missed_its_last_two_pings_does_not_send_it_the_pages_of_a_scan(
    settings: Settings, tmp_path: Path
) -> None:
    _refused_as_silent(settings, tmp_path, _scanned)


def test_a_machine_that_knows_no_pings_is_pinged_once_while_it_stays_connected(
    settings: Settings, tmp_path: Path
) -> None:
    heard: list[bytes] = []
    key = worker_key(tmp_path / "older")
    with canned(key, {HOME_PING.path: (404, b"")}, how=Canning(heard=heard)) as address:
        keep_connection(settings.home, "older", f"https://{key.key}@{LOOPBACK}:{address.port}")
        pulses = Pulses()
        for _ in range(3):
            pinged_once(settings.home, None, pulses)
    assert (len(heard), pulses.silence(address.address)) == (1, None)


def test_a_home_stops_pinging_when_it_stops(settings: Settings) -> None:
    def pinging() -> bool:
        return any(each.name == "sift-pings" for each in threading.enumerate())

    with running(settings, how=QUICKLY):
        assert pinging()
    assert until(lambda: not pinging())


def test_a_round_of_pings_that_fails_is_logged_and_the_next_one_pings_again(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    home, key = tmp_path / "home", worker_key(tmp_path / "older")
    write(home / CATALOG, "no catalog")
    pulses = Pulses()
    with (
        canned(key, {HOME_PING.path: (404, b"")}) as address,
        caplog.at_level(logging.ERROR, logger=LOGGER),
        pinging(home, None, pulses, every=0.01),
    ):
        assert until(lambda: UNPINGED in caplog.text)
        (home / CATALOG).unlink()
        keep_connection(home, "older", f"https://{key.key}@{LOOPBACK}:{address.port}")
        assert until(lambda: not pulses.knows_pings(address.address))


def test_a_round_of_pings_that_recursed_too_deep_ends_the_pinging() -> None:
    def recursed() -> None:
        raise RecursionError("maximum recursion depth exceeded")

    with pytest.raises(RecursionError):
        pinged_until(recursed, threading.Event(), 0.001)
