from dataclasses import replace
from pathlib import Path

import pytest

from sift.api.serving import MachineAddress
from sift.interfaces.server.keys import worker_key
from sift.remote.pings import HOME_PING, PINGING, WORKER_PING, Ping, pinged
from sift.remote.pulses import Pulses
from tests.waits import clock_at
from tests.workers import LOOPBACK, canned, nobody_listens

PINGED = HOME_PING.path


def _twice(address: MachineAddress, ping: Ping = HOME_PING, after: float | None = None) -> Pulses:
    pulses = Pulses()
    for _ in range(2):
        waits = PINGING if after is None else replace(PINGING, clock=clock_at(after))
        pinged(pulses, address, ping, waits=waits)
    return pulses


@pytest.mark.parametrize("status, knows", [(204, True), (401, True), (404, False)])
def test_a_machine_that_answers_a_ping_in_any_way_is_heard(tmp_path: Path, status: int, *, knows: bool) -> None:
    with canned(worker_key(tmp_path), {PINGED: (status, b"")}) as address:
        pulses = _twice(address)
    assert (pulses.silence(address.address), pulses.knows_pings(address.address)) == (None, knows)


def test_a_worker_is_pinged_where_it_says_what_it_runs(tmp_path: Path) -> None:
    with canned(worker_key(tmp_path), {WORKER_PING.path: (200, b"{}")}) as address:
        pulses = _twice(address, WORKER_PING)
    assert pulses.silence(address.address) is None


def test_a_machine_where_nothing_listens_misses_its_pings(tmp_path: Path) -> None:
    address = MachineAddress(LOOPBACK, nobody_listens(), worker_key(tmp_path).token, "p1n")
    silence = _twice(address).silence(address.address)
    assert silence is not None
    assert silence.startswith("has not answered the last 2 pings: ")


def test_a_machine_showing_another_certificate_misses_its_pings(tmp_path: Path) -> None:
    other = worker_key(tmp_path / "other")
    with canned(worker_key(tmp_path), {PINGED: (204, b"")}) as address:
        pulses = _twice(replace(address, pin=other.pin))
    assert pulses.silence(address.address) == (
        "has not answered the last 2 pings: it shows another certificate than its key"
    )


@pytest.mark.parametrize("after, silent", [(PINGING.answer - 1.0, False), (PINGING.answer + 0.01, True)])
def test_a_ping_is_given_5_seconds_in_all(tmp_path: Path, after: float, *, silent: bool) -> None:
    with canned(worker_key(tmp_path), {PINGED: (204, b"")}) as address:
        silence = _twice(address, after=after).silence(address.address)
    assert (silence is not None, PINGING.answer) == (silent, 5.0)
    if silent:
        assert silence == "has not answered the last 2 pings: The read operation timed out"


def test_an_answered_ping_keeps_how_long_the_answer_took_and_when_it_came(tmp_path: Path) -> None:
    with canned(worker_key(tmp_path), {PINGED: (204, b"")}) as address:
        pulses = _twice(address)
    heard = pulses.of(address.address)
    assert heard.round_trip is not None
    assert heard.heard_at is not None
    assert 0.0 < heard.round_trip < PINGING.answer
