import dataclasses
import sys
from types import MappingProxyType

from sift.api.events import Event
from sift.api.serving import ServeHome
from sift.interfaces.acts.acting import Acting
from sift.interfaces.server.endpoint import ThisSift
from sift.interfaces.server.handled import HANDLED, Handled
from sift.interfaces.server.open_files import open_files_kept, raise_own_open_files
from sift.interfaces.server.serving import SERVE, Serve, serve
from sift.settings import Settings
from sift.storage.readers import ReaderAllowance
from tests.serving import asked, running


def test_the_home_process_allows_all_its_searches_readers_ahead_from_one_allowance(settings: Settings) -> None:
    seen = list[object]()

    def kept(handled: Handled) -> Handled:
        def run(acting: Acting, data: object) -> object:
            seen.append(acting.readers_ahead)
            return handled.run(acting, data)

        return dataclasses.replace(handled, run=run)

    with running(settings, MappingProxyType({name: kept(each) for name, each in HANDLED.items()})) as server:
        asked(server, "status", {})
        asked(server, "search", {"query": "kestrel"})
    first, second = seen
    assert isinstance(first, ReaderAllowance)
    assert first is second is server.serving.readers_ahead


def test_the_home_process_raises_its_limit_of_open_files_and_one_served_for_a_test_leaves_it() -> None:
    assert (SERVE.open_files, Serve().open_files) == (raise_own_open_files, open_files_kept)


def test_serve_raises_its_limit_of_open_files_before_it_serves(settings: Settings) -> None:
    done = list[str]()
    how = Serve(lambda _: done.append("served"), open_files=lambda: done.append("raised"))
    serve(settings, ServeHome(port=0), ThisSift(lambda: "2.0.0", sys.platform), list[Event]().append, how)
    assert done == ["raised", "served"]
