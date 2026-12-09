import http.client
import subprocess
import sys
from pathlib import Path

import pytest

from sift.api.serving import worker_address
from sift.inference.remote import INFO
from sift.interfaces.server.endpoint import found
from tests.serving import unchecked_tls
from tests.surface import process
from tests.surface.test_serve_cli import answers
from tests.tiny_model import tiny_models
from tests.waits import until

PAST_A_SELECTOR = 640
HELD = """
import select
import socket
import sys
from sift.interfaces.server.open_files import raise_own_open_files

raise_own_open_files()
held = [socket.create_connection(("127.0.0.1", int(sys.argv[1])), 30) for _ in range(int(sys.argv[2]))]
select.select([held[-1]], [], [], 30)
print(len(held))
"""


def held_idle(port: int) -> str:
    done = subprocess.run(
        [sys.executable, "-c", HELD, str(port), str(PAST_A_SELECTOR)],
        capture_output=True,
        text=True,
        check=False,
        timeout=180,
    )
    assert done.returncode == 0, done.stderr
    return done.stdout


def lent_answers(remote: str) -> bool:
    address = worker_address(remote)
    connection = http.client.HTTPSConnection(address.host, address.port, timeout=30, context=unchecked_tls())
    try:
        connection.request("GET", INFO, headers={"Authorization": f"Bearer {address.token}"})
        return connection.getresponse().status == http.client.OK
    except OSError:
        return False
    finally:
        connection.close()


def test_sift_serve_outlives_more_idle_sockets_than_a_selector_takes_and_answers_once_they_are_gone(
    tmp_path: Path,
) -> None:
    home = tmp_path / "home"
    settings = process.settings_of(home)
    with process.served(home) as running:
        endpoint = found(settings)
        assert endpoint is not None
        assert held_idle(endpoint.port) == f"{PAST_A_SELECTOR}\n"
        assert (running.poll(), until(lambda: answers(settings))) == (None, True)
    assert running.returncode == 0


def test_sift_worker_outlives_more_idle_sockets_than_a_selector_takes_and_answers_once_they_are_gone(
    tmp_path: Path, tmp_path_factory: pytest.TempPathFactory
) -> None:
    tiny = tiny_models(tmp_path_factory.mktemp("models"))
    with process.lending(tmp_path / "home", str(tiny), str(tiny.parent / "reranker")) as lent:
        port = worker_address(lent.remote).port
        assert held_idle(port) == f"{PAST_A_SELECTOR}\n"
        assert (lent.running.poll(), until(lambda: lent_answers(lent.remote))) == (None, True)
    assert lent.running.returncode == 0, lent.said
