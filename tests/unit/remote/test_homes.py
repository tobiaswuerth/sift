import itertools
import json
import socket
import ssl
import threading
from contextlib import closing
from pathlib import Path
from typing import cast

import pytest

from sift.api.collections import AddCollection, Audience, SharedCollection
from sift.api.errors import InvalidRequestError, NotFoundError, Problem, SiftError, StoreUnavailableError
from sift.api.serving import MachineAddress
from sift.api.sharing import FindCandidates, NamedMachine, ShareCollections
from sift.api.wire import CONTRACT, CONTRACT_HEADER, contract_text
from sift.app.collections import add
from sift.app.sharing import share
from sift.interfaces.server.keys import worker_key
from sift.remote.homes import HomesOverHttps
from sift.remote.pinned import Waits
from sift.settings import Settings
from tests.files import write
from tests.homes import indexed
from tests.serving import running
from tests.waits import joined, paused
from tests.workers import LOOPBACK, canned, nobody_listens

SPOKEN = {CONTRACT_HEADER: contract_text(CONTRACT)}
SHARED = "/api/shared"
NOTED = {"event": "Noted", "data": {"text": "the home was updated", "remedy": None}}
LISTED = {"answer": {"collections": [{"name": "notes", "documents": 1, "passages": 2}]}}


def lines(*said: object) -> bytes:
    return b"".join(json.dumps(each).encode() + b"\n" for each in said)


def listed(address: MachineAddress, audience: Audience = Audience.PEOPLE) -> tuple[SharedCollection, ...]:
    return HomesOverHttps().listed(NamedMachine("laptop", address), audience)


def test_a_home_s_notes_are_passed_over_and_its_answer_read(tmp_path: Path) -> None:
    with canned(worker_key(tmp_path), {SHARED: (200, lines(NOTED, LISTED))}, SPOKEN) as address:
        assert listed(address) == (SharedCollection("notes", 1, 2),)


@pytest.mark.parametrize("spoken, said", [({CONTRACT_HEADER: "9.0"}, "9.0"), ({}, "none")])
def test_a_home_whose_contract_this_sift_cannot_read_is_named_with_it(
    tmp_path: Path, spoken: dict[str, str], said: str
) -> None:
    with (
        canned(worker_key(tmp_path), {SHARED: (200, lines(LISTED))}, spoken) as address,
        pytest.raises(StoreUnavailableError) as refused,
    ):
        listed(address)
    assert refused.value.code is Problem.MACHINE_UNAVAILABLE
    assert (
        f"runs a sift whose contract {said} this sift ({contract_text(CONTRACT)}) cannot read" in refused.value.message
    )


@pytest.mark.parametrize(
    "status, body, kind, said",
    [
        (401, b"", InvalidRequestError, r"laptop \(https://127\.0\.0\.1:\d+\) refuses the key"),
        (
            404,
            lines({"error": {"kind": "not_found", "code": "not_found", "message": "no such command"}}),
            NotFoundError,
            "no such command",
        ),
        (503, b"", StoreUnavailableError, r"laptop \(https://127\.0\.0\.1:\d+\) holds as many connections"),
    ],
)
def test_a_home_that_refuses_says_why(
    tmp_path: Path, status: int, body: bytes, kind: type[SiftError], said: str
) -> None:
    with canned(worker_key(tmp_path), {SHARED: (status, body)}, SPOKEN) as address, pytest.raises(kind, match=said):
        listed(address)


def test_a_home_out_of_reach_or_showing_another_certificate_is_said_to_be_unavailable(tmp_path: Path) -> None:
    gone = MachineAddress(LOOPBACK, nobody_listens(), "t0ken", "p1n")
    with pytest.raises(StoreUnavailableError, match=r"laptop \(https://127\.0\.0\.1:\d+\) does not answer: "):
        listed(gone)
    with canned(worker_key(tmp_path / "one"), {SHARED: (200, lines(LISTED))}, SPOKEN) as address:
        other = MachineAddress(address.host, address.port, address.token, worker_key(tmp_path / "other").pin)
        with pytest.raises(StoreUnavailableError, match="shows another certificate than its key: not that machine"):
            listed(other)


def test_a_home_lists_its_agents_what_it_keeps_from_them_no_more(tmp_path: Path) -> None:
    (tmp_path / "user").mkdir()
    settings = Settings(home=tmp_path / "home", user=tmp_path / "user", cwd=tmp_path, state=tmp_path / "state")
    for name, agents in (("notes", True), ("plans", False)):
        write(tmp_path / name / "a.md", "# A\n\nA note.\n")
        add(settings.home, AddCollection(str(tmp_path / name), agents=agents))
    indexed(settings.home)
    share(settings.home, ShareCollections(("notes", "plans")))
    with running(settings, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        machine = NamedMachine("laptop", MachineAddress(LOOPBACK, shared.port, shared.key.token, shared.key.pin))
        asked = {
            audience: HomesOverHttps().listed(machine, audience) for audience in (Audience.PEOPLE, Audience.AGENTS)
        }
    assert {audience: [one.name for one in each] for audience, each in asked.items()} == {
        Audience.PEOPLE: ["notes", "plans"],
        Audience.AGENTS: ["notes"],
    }


def test_a_home_that_never_answers_is_given_up_within_the_budget_of_a_search() -> None:
    with socket.create_server((LOOPBACK, 0)) as silent:
        port = cast("tuple[str, int]", silent.getsockname())[1]
        machine = NamedMachine("laptop", MachineAddress(LOOPBACK, port, "t0ken", "p1n"))
        patient = HomesOverHttps(waits=Waits(connect=600.0, answer=600.0))
        with pytest.raises(StoreUnavailableError, match="does not answer"):
            patient.candidates(machine, FindCandidates("robot", budget=0.2), Audience.PEOPLE)


def test_a_home_that_never_answers_a_search_is_given_up_after_its_budget_and_some_slack(tmp_path: Path) -> None:
    with socket.create_server((LOOPBACK, 0)) as dumb:
        port = cast("tuple[str, int]", dumb.getsockname())[1]
        key = worker_key(tmp_path)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.minimum_version = ssl.TLSVersion.TLSv1_2
        tls.load_cert_chain(key.certificate, key.private_key)
        accepted = threading.Thread(target=_held, args=(dumb, tls))
        accepted.start()
        machine = NamedMachine("laptop", MachineAddress(LOOPBACK, port, key.token, key.pin))
        hurried = itertools.count(0.0, 10.0).__next__
        patient = HomesOverHttps(waits=Waits(connect=600.0, answer=600.0, clock=hurried), slack=0.1)
        with pytest.raises(StoreUnavailableError, match="does not answer: The read operation timed out"):
            patient.candidates(machine, FindCandidates("robot", budget=0.2), Audience.PEOPLE)
        joined(accepted)


def _held(listening: socket.socket, tls: ssl.SSLContext) -> None:
    raw = listening.accept()[0]
    with closing(raw):
        try:
            with tls.wrap_socket(raw, server_side=True) as held:
                held.recv(1 << 16)
                paused(1)
        except OSError:
            return


def _answered_with(listening: socket.socket, tls: ssl.SSLContext, said: bytes) -> None:
    raw = listening.accept()[0]
    with closing(raw), tls.wrap_socket(raw, server_side=True) as held:
        held.recv(1 << 16)
        held.sendall(said)


@pytest.mark.parametrize(
    "said",
    [b"no status at all\r\n\r\n", b"HTTP/9.9 200 OK\r\n\r\n"],
    ids=["no status", "another protocol"],
)
def test_a_home_answering_no_http_is_said_to_be_unavailable(tmp_path: Path, said: bytes) -> None:
    with socket.create_server((LOOPBACK, 0)) as odd:
        port = cast("tuple[str, int]", odd.getsockname())[1]
        key = worker_key(tmp_path)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.minimum_version = ssl.TLSVersion.TLSv1_2
        tls.load_cert_chain(key.certificate, key.private_key)
        answering = threading.Thread(target=_answered_with, args=(odd, tls, said))
        answering.start()
        with pytest.raises(
            StoreUnavailableError, match=r"laptop \(https://127\.0\.0\.1:\d+\) answered what"
        ) as refused:
            listed(MachineAddress(LOOPBACK, port, key.token, key.pin))
        joined(answering)
    assert refused.value.code is Problem.MACHINE_UNAVAILABLE
