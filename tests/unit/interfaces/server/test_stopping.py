import signal
import sys
import threading
from functools import partial
from pathlib import Path
from types import FrameType

import pytest

from sift.api.events import Event, Listening
from sift.api.serving import ServeHome
from sift.interfaces.server.endpoint import Endpoint, ThisSift, found, own_endpoint, written
from sift.interfaces.server.jobs import Jobs
from sift.interfaces.server.serving import STOPPING_SIGNALS, Serve, serve, signals_sent_to
from sift.settings import Settings
from tests.waits import joined

OUT_OF_RANGE = 9_999


def ignored(_signal: int, _frame: FrameType | None) -> None:
    return None


def signalled_once_written(sent: int, path: Path, endpoint: Endpoint) -> None:
    written(path, endpoint)
    signal.raise_signal(sent)


def named(sent: int) -> str:
    return signal.Signals(sent).name


@pytest.mark.parametrize("sent", [signal.SIGINT, *STOPPING_SIGNALS], ids=named)
def test_a_signal_to_stop_right_after_the_home_process_lists_itself_stops_it_as_at_any_other_time(
    settings: Settings, sent: int
) -> None:
    stopping, said = (signal.SIGINT, *STOPPING_SIGNALS), list[Event]()
    before = [signal.getsignal(each) for each in stopping]
    how = Serve(write_endpoint=partial(signalled_once_written, sent))
    plain = ServeHome(port=0, plain=True)
    served = serve(settings, plain, ThisSift(lambda: "2.0.0", sys.platform), said.append, how)
    assert (served.url.startswith("http://127.0.0.1:"), said) == (True, [Listening(served.url, str(settings.home))])
    assert (found(settings), own_endpoint(settings).exists()) == (None, False)
    assert [signal.getsignal(each) for each in stopping] == before


def test_handlers_put_in_place_are_put_back_though_a_later_one_could_not_be() -> None:
    before = signal.getsignal(signal.SIGINT)
    with pytest.raises(ValueError, match="signal"), signals_sent_to(ignored, (signal.SIGINT, OUT_OF_RANGE)):
        pass
    assert signal.getsignal(signal.SIGINT) is before


def test_jobs_are_stopped_from_the_thread_that_holds_them_as_a_signal_handler_does() -> None:
    jobs, stopped = Jobs(), threading.Event()

    def stopping() -> None:
        with jobs.lock:
            jobs.stop_all()
        stopped.set()

    thread = threading.Thread(target=stopping, daemon=True)
    thread.start()
    assert stopped.wait(5)
    joined(thread, 5)
