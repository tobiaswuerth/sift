import socket
import ssl
from collections.abc import Generator, Mapping
from contextlib import contextmanager
from dataclasses import dataclass
from functools import partial
from types import MappingProxyType
from typing import cast, override

import uvicorn
from starlette.applications import Starlette
from starlette.middleware import Middleware
from starlette.routing import Route

from sift.api.collections import Audience
from sift.api.sharing import AUDIENCE_HEADER, HEARD
from sift.interfaces.acts import collections, links, searching, sharing
from sift.interfaces.server.app import Door, Serving, command_route, pinged, unknown_command
from sift.interfaces.server.handled import Handled, handled
from sift.interfaces.server.handshakes import HANDSHAKE_SECONDS, SHUTDOWN_SECONDS, HandshakesInTime
from sift.interfaces.server.keys import MachineKey, unread_key
from sift.interfaces.server.routes import CountingRequests
from sift.remote.pings import HOME_PING

SHARED_HANDLED: Mapping[str, Handled] = MappingProxyType(
    dict(
        (
            handled(collections.GET),
            handled(sharing.LIST_SHARED),
            handled(sharing.CANDIDATES),
            handled(searching.SIMILAR),
            handled(searching.MENTIONS),
            handled(links.LINKS),
        )
    )
)


class Unsignalled(HandshakesInTime):
    @override
    @contextmanager
    def capture_signals(self) -> Generator[None]:
        yield


@dataclass(frozen=True, slots=True, eq=False)
class SharedServer:
    key: MachineKey
    server: uvicorn.Server
    socket: socket.socket
    port: int
    host: str


def shared_app(serving: Serving, token: str, served: Mapping[str, Handled] = SHARED_HANDLED) -> Starlette:
    door = Door(token, AUDIENCE_HEADER, HEARD, Audience.REMOTE_PEOPLE)
    pinging = Route(HOME_PING.path, partial(pinged, serving, door), methods=[HOME_PING.method])
    return Starlette(
        routes=[*(command_route(serving, name, each, door) for name, each in served.items()), pinging],
        middleware=[Middleware(CountingRequests, activity=serving.activity, unwatched=frozenset({HOME_PING.path}))],
        exception_handlers={404: unknown_command, 405: unknown_command},
    )


def unsignalled(config: uvicorn.Config, key: MachineKey) -> Unsignalled:
    try:
        config.load()
    except ssl.SSLError as error:
        raise unread_key(key.certificate.parent, error) from None
    cast("ssl.SSLContext", config.ssl).minimum_version = ssl.TLSVersion.TLSv1_2
    return Unsignalled(config, HANDSHAKE_SECONDS, SHUTDOWN_SECONDS)
