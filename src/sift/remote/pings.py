import http.client
from dataclasses import dataclass

from sift.api.errors import SiftError, StoreUnavailableError
from sift.api.serving import MachineAddress
from sift.remote.lines import reason_of
from sift.remote.pinned import PinnedConnection, Resolve, Spoken, Waits, addresses
from sift.remote.pulses import Pulses

PING_SECONDS = 5.0
PINGING = Waits(connect=PING_SECONDS, answer=PING_SECONDS)
UNKNOWN_PATH = 404
PINGED = Spoken(
    "its name resolves to no address this Python can connect to",
    "it shows another certificate than its key",
    "",
    "",
    StoreUnavailableError,
)


@dataclass(frozen=True, slots=True)
class Ping:
    method: str
    path: str


HOME_PING = Ping("POST", "/api/ping")
WORKER_PING = Ping("GET", "/")


def _status(address: MachineAddress, ping: Ping, resolve: Resolve, waits: Waits) -> int:
    connection = PinnedConnection(address, resolve, waits, PINGED)
    try:
        connection.opened()
        connection.request(ping.method, ping.path, headers={"Authorization": f"Bearer {address.token}"})
        with connection.getresponse() as response:
            return response.status
    finally:
        connection.close()


def pinged(
    pulses: Pulses, address: MachineAddress, ping: Ping, resolve: Resolve = addresses, waits: Waits = PINGING
) -> None:
    try:
        status = _status(address, ping, resolve, waits)
    except SiftError as error:
        pulses.missed(address.address, error.message)
    except (OSError, http.client.HTTPException) as error:
        pulses.missed(address.address, reason_of(error))
    else:
        pulses.answered(address.address, knows_pings=status != UNKNOWN_PATH)
