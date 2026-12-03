import http.client
import io
import json
import logging
import select
import socket
from typing import cast

import pytest

from sift.api.errors import Problem, StoreUnavailableError
from sift.api.links import ListUnresolved
from sift.interfaces.acts.links import UNRESOLVED
from sift.interfaces.server.client import BUSY, BUSY_REMEDY, sent
from sift.interfaces.server.endpoint import ThisSift
from sift.interfaces.server.proxy import Pipes, proxied
from sift.interfaces.server.serving import HomeServer, Serve
from sift.settings import Settings
from tests.homes import quiet
from tests.serving import VERSION, running
from tests.waits import until

HEAD = b"POST /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\n"
TRICKLED = HEAD + b"X-Slow: " + b"a" * 400
QUICKLY = Serve(keep_alive_seconds=1)
LONGEST_WAIT = 10.0
UNHURRIED_SECONDS = 600
UNANSWERED_SECONDS = 0.5
LARGE = b" " * (4 << 20)


def opened(server: HomeServer) -> socket.socket:
    return socket.create_connection(("127.0.0.1", server.endpoint.port), timeout=LONGEST_WAIT)


def requested(method: str, path: str, authorization: str, body: bytes = b"{}") -> bytes:
    given = f"Authorization: {authorization}\r\n" if authorization else ""
    head = f"{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{given}Content-Length: {len(body)}\r\n\r\n"
    return head.encode() + body


def answered_on(left: socket.socket, request: bytes) -> int:
    left.sendall(request)
    response = http.client.HTTPResponse(left)
    response.begin()
    response.read()
    return response.status


def closed(left: socket.socket) -> bool:
    try:
        return left.recv(1) == b""
    except (ConnectionResetError, ConnectionAbortedError):
        return True
    except TimeoutError:
        return False


def kept(server: HomeServer) -> http.client.HTTPConnection:
    connection = http.client.HTTPConnection("127.0.0.1", server.endpoint.port, timeout=LONGEST_WAIT)
    connection.request("POST", "/api/status", b"{}", {"Authorization": f"Bearer {server.endpoint.token}"})
    with connection.getresponse() as response:
        assert (response.status, response.read().endswith(b"\n")) == (http.client.OK, True)
    return connection


def test_a_request_head_unfinished_for_long_is_closed(settings: Settings) -> None:
    with running(settings, how=QUICKLY) as server, opened(server) as left:
        left.sendall(HEAD)
        assert closed(left)


def test_a_head_trickled_a_byte_at_a_time_is_closed_by_its_deadline_all_the_same(settings: Settings) -> None:
    with running(settings, how=QUICKLY) as server, opened(server) as left:
        ended = None
        for at in range(len(TRICKLED)):
            if select.select([left], [], [], 0.05)[0]:
                ended = at
                break
            left.sendall(TRICKLED[at : at + 1])
        assert (ended is not None, closed(left)) == (True, True)


def test_a_second_head_unfinished_for_long_on_a_kept_connection_is_closed(settings: Settings) -> None:
    with running(settings, how=QUICKLY) as server:
        connection = kept(server)
        try:
            left = connection.sock
            left.sendall(HEAD)
            assert closed(left)
        finally:
            connection.close()


@pytest.mark.parametrize("authorization, body", [("", b"{}"), ("Bearer wrong", b"{}"), ("", LARGE)])
def test_a_connection_refused_for_want_of_the_token_is_closed_and_one_with_it_is_kept_for_the_next_request(
    settings: Settings, authorization: str, body: bytes
) -> None:
    with (
        running(settings, how=Serve(keep_alive_seconds=UNHURRIED_SECONDS)) as server,
        opened(server) as refused,
        opened(server) as admitted,
    ):
        status = requested("POST", "/api/status", f"Bearer {server.endpoint.token}")
        wrong = requested("POST", "/api/status", authorization, body)
        assert (answered_on(refused, wrong), closed(refused)) == (401, True)
        assert [answered_on(admitted, status) for _ in range(2)] == [200, 200]


def test_past_its_most_connections_the_home_process_is_busy_and_says_so(settings: Settings) -> None:
    with running(settings, how=Serve(most_connections=3)) as server:
        held = [kept(server), kept(server)]
        try:
            with pytest.raises(StoreUnavailableError) as refused:
                sent(server.endpoint, UNRESOLVED, ListUnresolved(), quiet)
        finally:
            for connection in held:
                connection.close()
        assert (str(refused.value), refused.value.code, refused.value.remedy) == (BUSY, Problem.BUSY, BUSY_REMEDY)


def test_past_its_most_connections_the_home_process_tells_an_agent_it_is_busy_in_an_answer_to_its_message(
    settings: Settings,
) -> None:
    asked = json.dumps({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}).encode()
    out = io.BytesIO()
    with running(settings, how=Serve(most_connections=3)) as server:
        held = [kept(server), kept(server)]
        try:
            proxied(settings, ThisSift(lambda: VERSION, "linux"), quiet, Pipes(io.BytesIO(asked), out))
        finally:
            for connection in held:
                connection.close()
    answered = cast("dict[str, object]", json.loads(out.getvalue()))
    assert answered == {
        "jsonrpc": "2.0",
        "id": 7,
        "error": {"code": -32603, "message": f"{BUSY}; fix: {BUSY_REMEDY}"},
    }


def bodiless(path: str, given: bytes = b"") -> bytes:
    kind = b"Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n"
    return f"POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n".encode() + kind + given + b"Content-Length: 100\r\n\r\n{"


def test_a_request_whose_body_does_not_come_in_time_is_refused_as_too_slow(settings: Settings) -> None:
    with running(settings, how=Serve(body_seconds=0.5)) as server:
        token = f"Authorization: Bearer {server.endpoint.token}\r\n".encode()
        for head in (bodiless("/mcp"), bodiless("/api/status", token)):
            with opened(server) as left:
                left.sendall(head)
                assert left.recv(12) == b"HTTP/1.1 408"


def test_a_request_refused_for_want_of_the_token_whose_body_does_not_come_is_answered_and_closed_in_time(
    settings: Settings,
) -> None:
    with (
        running(settings, how=Serve(body_seconds=0.5, keep_alive_seconds=UNHURRIED_SECONDS)) as server,
        opened(server) as left,
    ):
        assert (answered_on(left, bodiless("/api/status")), closed(left)) == (401, True)


def test_a_request_refused_for_want_of_the_token_is_answered_once_its_body_is_read_and_then_closed(
    settings: Settings,
) -> None:
    unhurried = Serve(body_seconds=UNHURRIED_SECONDS, keep_alive_seconds=UNHURRIED_SECONDS)
    body = b"{}"
    with running(settings, how=unhurried) as server, opened(server) as left:
        left.sendall(requested("POST", "/api/status", "", body).removesuffix(body))
        assert select.select([left], [], [], UNANSWERED_SECONDS)[0] == []
        assert (answered_on(left, body), closed(left)) == (401, True)


def test_a_client_gone_before_its_body_came_is_noted_without_an_error(
    settings: Settings, caplog: pytest.LogCaptureFixture
) -> None:
    caplog.set_level(logging.INFO)
    with running(settings) as server:
        with opened(server) as left:
            left.sendall(bodiless("/mcp"))
        assert until(lambda: "left before the body of its request came" in caplog.text)
    assert [record.getMessage() for record in caplog.records if record.levelno >= logging.ERROR] == []
