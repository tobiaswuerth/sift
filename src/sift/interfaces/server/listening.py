import socket
import weakref
from typing import override

MOST_SOCKETS = 384


class Refusing(socket.socket):
    def __init__(self, made: socket.socket, most: int) -> None:
        super().__init__(made.family, made.type, made.proto, made.detach())
        self.most: int = most
        self.accepted: weakref.WeakSet[socket.socket] = weakref.WeakSet()

    def open_accepted(self) -> int:
        return sum(1 for each in self.accepted if each.fileno() != -1)

    @override
    def accept(self) -> tuple[socket.socket, object]:
        while True:
            taken = super().accept()
            if self.open_accepted() < self.most:
                self.accepted.add(taken[0])
                return taken
            taken[0].close()
