import select
import socket
from collections.abc import Generator
from contextlib import ExitStack, contextmanager
from typing import cast

import pytest

from sift.interfaces.server.listening import MOST_SOCKETS
from sift.interfaces.server.serving import LOCALHOST, Serve, bound
from sift.settings import Settings
from tests.serving import running
from tests.unit.interfaces.server.test_connections import LONGEST_WAIT, UNHURRIED_SECONDS, closed

FEW = 3


@contextmanager
def listening(most: int) -> Generator[tuple[socket.socket, int]]:
    with bound(0, LOCALHOST, most) as made:
        yield made, cast("tuple[str, int]", made.getsockname())[1]


def reaching(port: int) -> socket.socket:
    return socket.create_connection((LOCALHOST, port), timeout=LONGEST_WAIT)


def few(port: int, host: str) -> socket.socket:
    return bound(port, host, FEW)


def only_the_one_past_the_most_closed(port: int) -> bool:
    with ExitStack() as held:
        made = [held.enter_context(reaching(port)) for _ in range(FEW + 1)]
        return select.select(made, [], [], LONGEST_WAIT)[0] == [made[-1]]


def test_the_home_process_and_the_worker_keep_well_under_the_512_sockets_a_selector_on_windows_takes() -> None:
    assert MOST_SOCKETS == 384


def test_a_listening_socket_takes_connections_up_to_its_most_and_refuses_those_past_it() -> None:
    with listening(2) as (made, port), reaching(port), reaching(port), reaching(port) as third:
        made.settimeout(LONGEST_WAIT)
        first, second = made.accept()[0], made.accept()[0]
        made.settimeout(0)
        with first, second, pytest.raises(BlockingIOError):
            made.accept()
        assert closed(third)


def test_a_listening_socket_takes_a_connection_again_once_one_it_took_is_closed() -> None:
    with listening(1) as (made, port), reaching(port), reaching(port) as refused:
        made.settimeout(LONGEST_WAIT)
        first = made.accept()[0]
        made.settimeout(0)
        with pytest.raises(BlockingIOError):
            made.accept()
        first.close()
        made.settimeout(LONGEST_WAIT)
        with reaching(port) as again, made.accept()[0] as taken:
            again.sendall(b"x")
            assert (closed(refused), taken.recv(1)) == (True, b"x")


def test_the_home_process_closes_a_connection_past_its_most_at_once_and_keeps_those_within_it(
    settings: Settings,
) -> None:
    with running(settings, how=Serve(bind=few, keep_alive_seconds=UNHURRIED_SECONDS)) as server:
        assert only_the_one_past_the_most_closed(server.endpoint.port)
