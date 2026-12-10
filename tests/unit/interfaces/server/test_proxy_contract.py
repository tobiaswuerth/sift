import io
import os
import socket
import threading
from typing import cast

import pytest

from sift.interfaces.server.endpoint import SERVER, SERVING, Endpoint, ThisSift, own_endpoint, written
from sift.interfaces.server.proxy import Pipes, Starting, proxied
from sift.settings import Settings
from sift.storage.writer import sole_writer
from tests.homes import quiet
from tests.serving import OLDER, VERSION, home_of, older_refused
from tests.unit.interfaces.server.test_proxy import (
    HELLO,
    LISTED,
    READY,
    SEARCHED,
    answers,
    connections_waiting,
    lines,
    served_until,
)
from tests.waits import WAITED, joined, until


@pytest.mark.parametrize("platform", ["win32", "linux"])
def test_a_home_process_of_an_older_contract_is_refused_each_message_until_it_leaves_and_one_of_this_sift_answers(
    settings: Settings, platform: str
) -> None:
    settings.home.mkdir(parents=True)
    out, started, stop, threads = io.BytesIO(), list[Settings](), threading.Event(), list[threading.Thread]()

    def start(asked: Settings, _idle: int) -> None:
        started.append(asked)
        threads.append(threading.Thread(target=served_until, args=(stop, asked)))
        threads[-1].start()

    reading, writing = (os.fdopen(each, mode) for each, mode in zip(os.pipe(), ("rb", "wb"), strict=True))
    with socket.create_server(("127.0.0.1", 0)) as older:
        port = cast("tuple[str, int]", older.getsockname())[1]
        endpoint = Endpoint(port, os.getpid(), "t", OLDER, (), (2, 0))
        written(own_endpoint(settings), endpoint)
        args = (
            settings,
            ThisSift(lambda: VERSION, platform),
            quiet,
            Pipes(reading, out),
            Starting(start, quiet=WAITED),
        )
        proxy = threading.Thread(target=proxied, args=args)
        try:
            with sole_writer(settings.home / SERVER, SERVING):
                proxy.start()
                _ = writing.write(lines(LISTED, READY, SEARCHED).getvalue())
                writing.flush()
                assert until(lambda: len(answers(out)) == 2)
            own_endpoint(settings).unlink()
            asked = connections_waiting(older)
            _ = writing.write(lines(HELLO).getvalue())
        finally:
            writing.close()
            joined(proxy, 60)
            stop.set()
            for thread in threads:
                joined(thread, 30)
            reading.close()
    found = answers(out)
    said, fix = older_refused(endpoint, "2.0", platform)
    refused = {"code": -32603, "message": f"{said}; fix: {fix}"}
    assert (found[2].get("error"), found["three"].get("error")) == (refused, refused)
    assert (asked, started, "result" in found[1]) == (0, [settings], True)


def test_a_home_process_of_a_newer_minor_contract_is_passed_each_message(settings: Settings) -> None:
    out = io.BytesIO()
    with home_of(settings, (2, 9)):
        proxied(settings, ThisSift(lambda: VERSION, "linux"), quiet, Pipes(lines(LISTED), out))
    assert "result" in answers(out)[2]


def test_a_home_process_of_an_older_contract_that_took_the_home_while_one_was_started_is_refused_at_once(
    settings: Settings,
) -> None:
    settings.home.mkdir(parents=True)
    taken, release, out, threads = threading.Event(), threading.Event(), io.BytesIO(), list[threading.Thread]()
    with socket.create_server(("127.0.0.1", 0)) as older:
        port = cast("tuple[str, int]", older.getsockname())[1]
        endpoint = Endpoint(port, os.getpid(), "t", OLDER, (), (2, 0))

        def took(asked: Settings) -> None:
            with sole_writer(asked.home / SERVER, SERVING):
                written(own_endpoint(asked), endpoint)
                taken.set()
                assert release.wait(30)

        def start(asked: Settings, _idle: int) -> None:
            threads.append(threading.Thread(target=took, args=(asked,)))
            threads[-1].start()
            assert taken.wait(30)

        try:
            proxied(
                settings,
                ThisSift(lambda: VERSION, "darwin"),
                quiet,
                Pipes(lines(LISTED), out),
                Starting(start, patience=5.0, quiet=0.2),
            )
        finally:
            release.set()
            for thread in threads:
                joined(thread, 30)
        asked = connections_waiting(older)
    said, fix = older_refused(endpoint, "2.0", "darwin")
    (refused,) = answers(out).values()
    assert (refused.get("error"), asked) == ({"code": -32603, "message": f"{said}; fix: {fix}"}, 0)
