import http.client
import io
import json
import signal
import threading
from pathlib import Path

import pytest

from sift.interfaces.cli.main import Host, run
from sift.interfaces.console.progress import STOP_HINT
from sift.interfaces.server.endpoint import found, own_endpoint
from sift.settings import Settings
from tests.serving import home_of, older_refused, older_shown, running, version_asked
from tests.surface import process
from tests.surface.commands import ran
from tests.surface.stdio import answers_of
from tests.waits import until

THIS = "9.9.9"
TOOLS = {"jsonrpc": "2.0", "id": 2, "method": "tools/list"}


def answers(settings: Settings) -> bool:
    endpoint = found(settings)
    if endpoint is None:
        return False
    connection = http.client.HTTPConnection("127.0.0.1", endpoint.port, timeout=10)
    try:
        connection.request("POST", "/api/status", b"{}", {"Authorization": f"Bearer {endpoint.token}"})
        return connection.getresponse().status == http.client.OK
    except OSError:
        return False
    finally:
        connection.close()


def interrupted_once_answering(settings: Settings, answered: list[bool]) -> None:
    try:
        answered.append(until(lambda: answers(settings)))
    finally:
        signal.raise_signal(signal.SIGINT)


def test_ctrl_c_stops_sift_serve_saying_so_and_leaves_nothing_behind(settings: Settings) -> None:
    answered: list[bool] = []
    threading.Thread(target=interrupted_once_answering, args=(settings, answered), daemon=True).start()
    code, out, err = ran(settings, "serve", "--port", "0")
    assert answered == [True], "sift serve did not answer within 30 s"
    url = err.split("  ")[1]
    started = f"serve  {url}  {settings.home}\n stop  {STOP_HINT}\n"
    assert (code, out, err) == (0, "", f"{started} done  stopped serving {url}\n")
    assert (found(settings), own_endpoint(settings).exists()) == (None, False)
    said = next((settings.home / "logs").glob("serve-*.log")).read_text(encoding="utf-8")
    assert said.endswith(" INFO sift: ended with exit code 0\n")
    assert " INFO uvicorn.error: Started server process [" in said


def test_ctrl_c_stops_the_home_process_and_takes_its_endpoint_away(tmp_path: Path) -> None:
    home = tmp_path / "home"
    settings = process.settings_of(home)
    with process.served(home) as running:
        assert own_endpoint(settings).exists()
    assert (running.returncode, own_endpoint(settings).exists(), found(settings)) == (0, False, None)


def test_serve_over_stdio_takes_no_port_and_says_so(settings: Settings) -> None:
    code, out, err = ran(settings, "serve", "--stdio", "--port", "5")
    assert (code, out, err.startswith("error  --port: sift serve --stdio talks to the home process")) == (2, "", True)


def test_serve_beside_a_home_process_of_this_contract_says_commands_are_sent_to_it(settings: Settings) -> None:
    with running(settings) as server:
        found = ran(settings, "serve", "--port", "0")
    said = f"error  another sift serves this home on port {server.endpoint.port} (process {server.endpoint.pid})\n"
    assert found == (1, "", said + "  fix  commands are sent to it as they are; stop it to start another\n")


@pytest.mark.parametrize("platform", ["win32", "linux"])
def test_serve_beside_a_home_process_of_an_older_contract_says_how_to_stop_it(
    settings: Settings, platform: str
) -> None:
    out, err = io.StringIO(), io.StringIO()
    with home_of(settings) as server:
        code = run(("serve", "--port", "0"), settings, out, err, Host(platform=platform))
    assert (code, out.getvalue(), err.getvalue()) == (1, "", older_shown(server.endpoint, "2.0", platform))


def through_stdio_here(settings: Settings, host: Host) -> int:
    return run(("serve", "--stdio"), settings, io.StringIO(), io.StringIO(), host)


def stdio_asked(*messages: object) -> io.BytesIO:
    return io.BytesIO(b"".join(json.dumps(each).encode() + b"\n" for each in messages))


@pytest.mark.parametrize("platform", ["win32", "linux", "darwin"])
def test_serve_over_stdio_refuses_a_home_process_of_an_older_contract_naming_this_sift_and_how_to_stop_it(
    settings: Settings, platform: str
) -> None:
    written, asked = io.BytesIO(), list[str]()
    sent = stdio_asked(TOOLS)
    host = Host(platform=platform, version=version_asked(asked, THIS), stdio=lambda: (sent, written))
    with home_of(settings) as server:
        code = through_stdio_here(settings, host)
    said, fix = older_refused(server.endpoint, "2.0", platform, THIS)
    (answer,) = answers_of(written.getvalue().decode()).values()
    assert (code, answer, asked) == (
        0,
        {"jsonrpc": "2.0", "id": 2, "error": {"code": -32603, "message": f"{said}; fix: {fix}"}},
        [THIS],
    )


def test_serve_over_stdio_answered_by_a_home_process_it_can_read_does_not_read_this_sift_s_version(
    settings: Settings,
) -> None:
    written, asked = io.BytesIO(), list[str]()
    sent = stdio_asked(TOOLS)
    host = Host(platform="win32", version=version_asked(asked, THIS), stdio=lambda: (sent, written))
    with running(settings):
        code = through_stdio_here(settings, host)
    (answer,) = answers_of(written.getvalue().decode()).values()
    assert (code, "result" in answer, asked) == (0, True, [])
