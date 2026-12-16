import errno
import select
import socket
import weakref
from collections import deque
from collections.abc import Generator
from contextlib import ExitStack, contextmanager
from dataclasses import dataclass
from typing import cast

import pytest

from sift.interfaces.server.endpoint import LOCALHOST
from sift.interfaces.server.listening import MOST_REFUSED_AT_ONCE, MOST_SOCKETS, REFUSED, admitted
from sift.interfaces.server.serving import Serve, bound
from sift.settings import Settings
from tests.serving import running
from tests.unit.interfaces.server.test_connections import LONGEST_WAIT, UNHURRIED_SECONDS, closed

FEW = 3
NONE_PENDING = "no connection is pending"


@contextmanager
def listening(most: int) -> Generator[tuple[socket.socket, int]]:
    with bound(0, LOCALHOST, most) as made:
        yield made, cast("tuple[str, int]", made.getsockname())[1]


def reaching(port: int) -> socket.socket:
    return socket.create_connection((LOCALHOST, port), timeout=LONGEST_WAIT)


def waiting_at(listener: socket.socket) -> bool:
    return select.select([listener], [], [], LONGEST_WAIT)[0] == [listener]


@dataclass(frozen=True, slots=True)
class Pending:
    waiting: deque[socket.socket]

    def accept(self) -> tuple[socket.socket, object]:
        if not self.waiting:
            raise BlockingIOError(errno.EAGAIN, NONE_PENDING)
        return self.waiting.popleft(), (LOCALHOST, 0)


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
        assert waiting_at(made)
        with first, second, pytest.raises(BlockingIOError):
            made.accept()
        assert closed(third)


def test_a_listening_socket_takes_a_connection_again_once_one_it_took_is_closed() -> None:
    with listening(1) as (made, port), reaching(port), reaching(port) as refused:
        made.settimeout(LONGEST_WAIT)
        first = made.accept()[0]
        made.settimeout(0)
        assert waiting_at(made)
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


def refused_once(pending: Pending, made: list[socket.socket]) -> tuple[str, int, int]:
    with pytest.raises(BlockingIOError) as refused:
        admitted(pending.accept, weakref.WeakSet(), 0)
    return refused.value.strerror or "", sum(each.fileno() == -1 for each in made), len(pending.waiting)


def test_a_listening_socket_past_its_most_closes_so_many_connections_at_a_time_and_hands_the_loop_back() -> None:
    with ExitStack() as held:
        made = [held.enter_context(socket.socket()) for _ in range(MOST_REFUSED_AT_ONCE + FEW)]
        pending = Pending(deque(made))
        first, second = refused_once(pending, made), refused_once(pending, made)
    said = REFUSED.format(count=MOST_REFUSED_AT_ONCE)
    assert (first, second) == ((said, MOST_REFUSED_AT_ONCE, FEW), (NONE_PENDING, len(made), 0))


@pytest.mark.parametrize("host, family", [("::1", socket.AF_INET6), ("127.0.0.1", socket.AF_INET)])
def test_an_address_is_bound_as_the_family_it_is_of(host: str, family: socket.AddressFamily) -> None:
    with bound(0, host) as made:
        assert (made.family, made.getsockname()[0]) == (family, host)


def test_a_name_with_an_address_of_each_family_is_bound_as_before_to_its_ipv4_one() -> None:
    with bound(0, "localhost") as made:
        assert made.family == socket.AF_INET


def test_every_ipv6_address_takes_ipv4_connections_too() -> None:
    with bound(0, "::") as made:
        port = cast("tuple[str, int, int, int]", made.getsockname())[1]
        with socket.create_connection((LOCALHOST, port), timeout=LONGEST_WAIT):
            pass
