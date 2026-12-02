import errno
import socket
import weakref
from collections.abc import Callable
from typing import override

MOST_SOCKETS = 384
MOST_REFUSED_AT_ONCE = 64
REFUSED = "closed {count} connections past the most at once: accept again to take the others"

type Taken = tuple[socket.socket, object]


def _open(accepted: weakref.WeakSet[socket.socket]) -> int:
    return sum(1 for each in accepted if each.fileno() != -1)


def admitted(accept: Callable[[], Taken], accepted: weakref.WeakSet[socket.socket], most: int) -> Taken:
    for _ in range(MOST_REFUSED_AT_ONCE):
        taken = accept()
        if _open(accepted) < most:
            accepted.add(taken[0])
            return taken
        taken[0].close()
    raise BlockingIOError(errno.EAGAIN, REFUSED.format(count=MOST_REFUSED_AT_ONCE))


class Refusing(socket.socket):
    def __init__(self, made: socket.socket, most: int) -> None:
        super().__init__(made.family, made.type, made.proto, made.detach())
        self.most: int = most
        self.accepted: weakref.WeakSet[socket.socket] = weakref.WeakSet()

    @override
    def accept(self) -> Taken:
        return admitted(super().accept, self.accepted, self.most)
