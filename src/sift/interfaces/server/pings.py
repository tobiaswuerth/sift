import logging
import threading
from collections.abc import Callable, Generator
from contextlib import contextmanager
from functools import partial
from pathlib import Path

from sift.api.serving import MachineAddress, machine_address
from sift.api.sharing import CONNECTED_ADDRESS
from sift.app.together import each_at_once
from sift.interfaces.server.bodies import LOGGER
from sift.remote.pings import HOME_PING, PING_SECONDS, WORKER_PING, Ping, pinged
from sift.remote.pulses import Pulses
from sift.storage.connections import connections

PING_EVERY_SECONDS = 10.0
UNPINGED = "the connected machines and the worker could not be pinged"

type PingTarget = tuple[MachineAddress, Ping]


def _targets(home: Path, worker: MachineAddress | None) -> list[PingTarget]:
    machines = [(machine_address(one.address, CONNECTED_ADDRESS), HOME_PING) for one in connections(home)]
    return machines if worker is None else [*machines, (worker, WORKER_PING)]


def _pinged(pulses: Pulses, target: PingTarget) -> None:
    pinged(pulses, *target)


def pinged_once(home: Path, worker: MachineAddress | None, pulses: Pulses) -> None:
    targets = _targets(home, worker)
    pulses.kept([address.address for address, _ in targets])
    each_at_once(partial(_pinged, pulses), [one for one in targets if pulses.knows_pings(one[0].address)])


def pinged_until(round_of_pings: Callable[[], None], stop: threading.Event, every: float) -> None:
    while True:
        try:
            round_of_pings()
        except RecursionError:
            raise
        except Exception:
            logging.getLogger(LOGGER).exception(UNPINGED)
        if stop.wait(every):
            return


@contextmanager
def pinging(
    home: Path, worker: MachineAddress | None, pulses: Pulses, every: float = PING_EVERY_SECONDS
) -> Generator[None]:
    stop = threading.Event()
    args = (partial(pinged_once, home, worker, pulses), stop, every)
    thread = threading.Thread(target=pinged_until, args=args, name="sift-pings", daemon=True)
    thread.start()
    try:
        yield
    finally:
        stop.set()
        thread.join(PING_SECONDS + 1.0)
