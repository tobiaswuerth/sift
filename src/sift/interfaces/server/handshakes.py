import asyncio
import socket
from functools import partial
from typing import TYPE_CHECKING, cast, override

import uvicorn

if TYPE_CHECKING:
    from collections.abc import Callable

UNBOUND = "it serves the sockets it is given and binds none itself: give it its socket"
HANDSHAKE_SECONDS = 5
SHUTDOWN_SECONDS = 5


class HandshakesInTime(uvicorn.Server):
    def __init__(self, config: uvicorn.Config, handshake_seconds: float, shutdown_seconds: float) -> None:
        super().__init__(config)
        self.handshake_seconds: float = handshake_seconds
        self.shutdown_seconds: float = shutdown_seconds

    @override
    async def startup(self, sockets: list[socket.socket] | None = None) -> None:
        if sockets is None:
            raise ValueError(UNBOUND)
        await super().startup(sockets=[])
        protocol = cast("Callable[..., asyncio.Protocol]", self.config.http_protocol_class)
        made = partial(protocol, config=self.config, server_state=self.server_state, app_state={})
        loop = asyncio.get_running_loop()
        for each in sockets:
            served = await loop.create_server(
                made,
                sock=each,
                ssl=self.config.ssl,
                backlog=self.config.backlog,
                ssl_handshake_timeout=self.handshake_seconds,
                ssl_shutdown_timeout=self.shutdown_seconds,
            )
            self.servers.append(served)
