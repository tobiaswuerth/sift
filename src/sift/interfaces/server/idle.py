import logging
import threading
from collections.abc import Callable, Generator
from contextlib import contextmanager

from sift.interfaces.server.bodies import LOGGER

IDLE_CHECK_SECONDS = 30.0
STOP_SECONDS = 5.0
RESTED = "the models were idle: they wait in RAM, off the GPU, until used again"
NOT_RESTED = "the idle models could not be let go; they are tried again"


def watched_idle(release: Callable[[], bool], stop: threading.Event, every: float = IDLE_CHECK_SECONDS) -> None:
    while not stop.wait(every):
        try:
            if release():
                logging.getLogger(LOGGER).info(RESTED)
        except RecursionError:
            raise
        except Exception:
            logging.getLogger(LOGGER).exception(NOT_RESTED)


@contextmanager
def resting(release: Callable[[], bool], every: float = IDLE_CHECK_SECONDS) -> Generator[None]:
    stop = threading.Event()
    watch = threading.Thread(target=watched_idle, args=(release, stop, every), name="sift-idle", daemon=True)
    watch.start()
    try:
        yield
    finally:
        stop.set()
        watch.join(STOP_SECONDS)
