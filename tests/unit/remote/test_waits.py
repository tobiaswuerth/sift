import json
import threading
from collections.abc import Callable
from dataclasses import replace
from functools import partial
from pathlib import Path

import pytest

from sift.api.collections import Audience
from sift.api.documents import GetDocuments, WantedDocument
from sift.api.errors import StoreUnavailableError
from sift.api.serving import MachineAddress
from sift.api.sharing import FindCandidates, NamedMachine
from sift.api.wire import CONTRACT, CONTRACT_HEADER, contract_text
from sift.interfaces.server.keys import worker_key
from sift.remote.homes import LISTING, REACH_REMEDY, HomesOverHttps
from sift.remote.pulses import Pulses
from tests.waits import clock_at, joined, missed_twice_later
from tests.workers import LOOPBACK, Canning, canned, nobody_listens

SPOKEN = {CONTRACT_HEADER: contract_text(CONTRACT)}
ANSWERS = {
    "/api/candidates": (200, b'{"answer": {"found": [], "model": null, "searched": 1}}\n'),
    "/api/get": (200, b'{"answer": {"found": [], "not_read": []}}\n'),
    "/api/shared": (200, b'{"answer": {"collections": []}}\n'),
}
MARGIN = 1.0

type Asking = Callable[[HomesOverHttps, NamedMachine], object]


def _searched(budget: float | None) -> Asking:
    def asked(homes: HomesOverHttps, machine: NamedMachine) -> object:
        return homes.candidates(machine, FindCandidates("robot", budget=budget), Audience.PEOPLE)

    return asked


def _read(homes: HomesOverHttps, machine: NamedMachine) -> object:
    return homes.documents(machine, GetDocuments((WantedDocument("notes/a.md"),)), Audience.PEOPLE)


ASKED: dict[str, tuple[Asking, float]] = {
    "a search without a budget": (_searched(None), 30.0),
    "a search with a budget of 3 s": (_searched(3.0), 8.0),
    "a reading": (_read, 30.0),
    "a listing": (partial(HomesOverHttps.listed, audience=Audience.PEOPLE), 30.0),
}


def _asked_at(tmp_path: Path, asking: Asking, after: float) -> object:
    with canned(worker_key(tmp_path), ANSWERS, SPOKEN) as address:
        homes = HomesOverHttps(waits=replace(LISTING, clock=clock_at(after)))
        return asking(homes, NamedMachine("laptop", address))


@pytest.mark.parametrize("asking, most", ASKED.values(), ids=ASKED.keys())
def test_another_machine_is_waited_for_at_most_so_long_in_all_connecting_included(
    tmp_path: Path, asking: Asking, most: float
) -> None:
    assert _asked_at(tmp_path, asking, most - MARGIN) is not None
    with pytest.raises(StoreUnavailableError, match="does not answer: The read operation timed out"):
        _asked_at(tmp_path, asking, most + 0.01)


@pytest.mark.parametrize("budget, given", [(None, 25.0), (3.0, 3.0)])
def test_a_search_gives_the_other_machine_its_own_budget_or_25_seconds(
    tmp_path: Path, budget: float | None, given: float
) -> None:
    heard: list[bytes] = []
    with canned(worker_key(tmp_path), ANSWERS, SPOKEN, Canning(heard=heard)) as address:
        _searched(budget)(HomesOverHttps(), NamedMachine("laptop", address))
    assert json.loads(heard[0])["budget"] == given


@pytest.mark.parametrize("missed", [1, 2])
def test_a_machine_that_missed_its_last_two_pings_is_not_asked_at_all(tmp_path: Path, missed: int) -> None:
    heard: list[bytes] = []
    pulses = Pulses()
    with canned(worker_key(tmp_path), ANSWERS, SPOKEN, Canning(heard=heard)) as address:
        for _ in range(missed):
            pulses.missed(address.address, "timed out")
        homes = HomesOverHttps(pulses=pulses)
        machine = NamedMachine("laptop", address)
        if missed == 1:
            _searched(None)(homes, machine)
        else:
            for asking, _ in ASKED.values():
                with pytest.raises(StoreUnavailableError, match="has not answered the last 2 pings") as unheard:
                    asking(homes, machine)
                assert (
                    unheard.value.message == f"laptop ({address.address}) has not answered the last 2 pings: timed out"
                )
    assert len(heard) == (1 if missed == 1 else 0)


def test_a_machine_being_connected_is_asked_whatever_its_pings_said_and_heard_anew(tmp_path: Path) -> None:
    pulses = Pulses()
    with canned(worker_key(tmp_path), ANSWERS, SPOKEN) as address:
        homes, machine = HomesOverHttps(pulses=pulses), NamedMachine("laptop", address)
        pulses.answered(address.address, knows_pings=False)
        assert homes.introduced(machine) == ()
        knows = pulses.knows_pings(address.address)
        pulses.missed(address.address, "timed out")
        pulses.missed(address.address, "timed out")
        assert homes.introduced(machine) == ()
    assert (knows, pulses.silence(address.address)) == (True, None)


def test_a_search_waiting_on_a_machine_gives_it_up_once_its_pings_find_it_gone(tmp_path: Path) -> None:
    held, pulses = threading.Event(), Pulses()
    with canned(worker_key(tmp_path), ANSWERS, SPOKEN, Canning(held={"/api/candidates": held})) as address:
        gone = threading.Thread(target=missed_twice_later, args=(pulses, address.address))
        gone.start()
        try:
            with pytest.raises(StoreUnavailableError) as given_up:
                _searched(None)(HomesOverHttps(pulses=pulses), NamedMachine("laptop", address))
        finally:
            held.set()
            joined(gone)
    said = f"laptop ({address.address}) has not answered the last 2 pings: timed out"
    assert (given_up.value.message, given_up.value.remedy) == (said, REACH_REMEDY)


def test_a_machine_that_cannot_be_connected_keeps_what_its_pings_said(tmp_path: Path) -> None:
    pulses = Pulses()
    address = MachineAddress(LOOPBACK, nobody_listens(), worker_key(tmp_path).token, "p1n")
    pulses.missed(address.address, "timed out")
    pulses.missed(address.address, "timed out")
    with pytest.raises(StoreUnavailableError, match="does not answer"):
        HomesOverHttps(pulses=pulses).introduced(NamedMachine("laptop", address))
    assert pulses.silence(address.address) == "has not answered the last 2 pings: timed out"
