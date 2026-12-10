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


@dataclass(frozen=True, slots=True)
class _Answer:
    status: int
    round_trip: float
    at: float


def _answer(address: MachineAddress, ping: Ping, resolve: Resolve, waits: Waits) -> _Answer:
    connection = PinnedConnection(address, resolve, waits, PINGED)
    try:
        connection.opened()
        sent = waits.clock()
        connection.request(ping.method, ping.path, headers={"Authorization": f"Bearer {address.token}"})
        with connection.getresponse() as response:
            at = waits.clock()
            return _Answer(response.status, at - sent, at)
    finally:
        connection.close()


def pinged(
    pulses: Pulses, address: MachineAddress, ping: Ping, resolve: Resolve = addresses, waits: Waits = PINGING
) -> None:
    try:
        answer = _answer(address, ping, resolve, waits)
    except SiftError as error:
        pulses.missed(address.address, error.message)
    except (OSError, http.client.HTTPException) as error:
        pulses.missed(address.address, reason_of(error))
    else:
        known = answer.status != UNKNOWN_PATH
        pulses.answered(address.address, knows_pings=known, round_trip=answer.round_trip, at=answer.at)
