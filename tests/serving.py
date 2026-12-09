import dataclasses
import http.client
import json
import ssl
import sys
import threading
from collections.abc import Callable, Generator, Mapping
from contextlib import contextmanager
from importlib.metadata import version
from types import MappingProxyType
from typing import cast

from sift.api.events import Event
from sift.api.serving import ServeHome
from sift.interfaces.acts.acting import Acting
from sift.interfaces.server.endpoint import Endpoint, ThisSift, own_endpoint, written
from sift.interfaces.server.handled import HANDLED, Handled
from sift.interfaces.server.serving import SERVE, HomeServer, Serve, held, listing, served_until_stopped
from sift.interfaces.server.shared import AUDIENCE_HEADER
from sift.settings import Settings
from tests.waits import joined, until

VERSION = version("sift-rag")
OLDER = "2.1.0"
STOPS = MappingProxyType({"win32": "taskkill -PID {pid} -F", "linux": "kill {pid}", "darwin": "kill {pid}"})


@contextmanager
def running(
    settings: Settings,
    handled: Mapping[str, Handled] = HANDLED,
    of: str = VERSION,
    how: Serve = SERVE,
    host: str | None = None,
) -> Generator[HomeServer]:
    heard, served = list[Event](), dataclasses.replace(how, handled=handled)
    asked = ServeHome(port=0, host=host, share_port=0)
    with (
        held(settings, asked, ThisSift(lambda: of, sys.platform), heard.append, served) as server,
        listing(server, served.write_endpoint),
    ):
        thread = threading.Thread(target=served_until_stopped, args=(server,), daemon=True)
        thread.start()
        assert until(lambda: server.server.started), "the home server did not start within 30 s"
        try:
            yield server
        finally:
            server.server.should_exit = True
            joined(thread, 30)


@contextmanager
def home_of(settings: Settings, contract: tuple[int, ...] = (2, 0)) -> Generator[HomeServer]:
    with running(settings, of=OLDER) as server:
        written(own_endpoint(settings), dataclasses.replace(server.endpoint, contract=contract))
        yield server


def version_asked(asked: list[str], version: str = VERSION) -> Callable[[], str]:
    def said() -> str:
        asked.append(version)
        return version

    return said


def restart_fix(endpoint: Endpoint, platform: str) -> str:
    fix = f"stop that process ({STOPS[platform].format(pid=endpoint.pid)}) and start sift serve again with this sift; "
    fix += "one that sift serve --stdio started for an agent leaves by itself after 15 idle minutes, "
    return fix + "or as its --idle-exit says"


def older_refused(endpoint: Endpoint, spoken: str, platform: str, ours: str = VERSION) -> tuple[str, str]:
    said = f"the home process on port {endpoint.port} (process {endpoint.pid}) runs sift {endpoint.version}, "
    said += f"whose contract {spoken} this sift {ours} (2.1) cannot read"
    return said, restart_fix(endpoint, platform)


def replaced_noted(endpoint: Endpoint, platform: str) -> tuple[str, str]:
    said = f"the home process on port {endpoint.port} (process {endpoint.pid}) runs sift {endpoint.version}, "
    said += "which was updated or removed since it started"
    return said, restart_fix(endpoint, platform)


def older_shown(endpoint: Endpoint, spoken: str, platform: str, ours: str = VERSION) -> str:
    said, fix = older_refused(endpoint, spoken, platform, ours)
    return f"error  {said}\n  fix  {fix}\n"


type Line = dict[str, object]


def asked(
    server: HomeServer, name: str, body: object, *, authorization: str | None = None, host: str | None = None
) -> tuple[int, list[Line]]:
    connection = http.client.HTTPConnection("127.0.0.1", server.endpoint.port, timeout=60)
    given = f"Bearer {server.endpoint.token}" if authorization is None else authorization
    headers = {"Authorization": given} if given else {}
    if host is not None:
        headers["Host"] = host
    sent = body if isinstance(body, bytes) else json.dumps(body).encode()
    try:
        connection.request("POST", f"/api/{name}", sent, headers)
        response = connection.getresponse()
        status, read = response.status, response.read()
    finally:
        connection.close()
    if not read.startswith(b"{"):
        return status, [{"text": read.decode()}]
    return status, [cast("Line", json.loads(line)) for line in read.split(b"\n") if line]


def unchecked_tls() -> ssl.SSLContext:
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    tls.minimum_version = ssl.TLSVersion.TLSv1_2
    tls.check_hostname = False
    tls.verify_mode = ssl.CERT_NONE
    return tls


def shared_asked(
    server: HomeServer, name: str, body: object, *, authorization: str | None = None, audience: str | None = None
) -> tuple[int, list[Line]]:
    shared = server.shared
    assert shared is not None, "the home process answers no other machine"
    connection = http.client.HTTPSConnection("127.0.0.1", shared.port, timeout=60, context=unchecked_tls())
    given = f"Bearer {shared.key.token}" if authorization is None else authorization
    headers = {"Authorization": given} if given else {}
    if audience is not None:
        headers[AUDIENCE_HEADER] = audience
    try:
        connection.request("POST", f"/api/{name}", json.dumps(body).encode(), headers)
        response = connection.getresponse()
        status, read = response.status, response.read()
    finally:
        connection.close()
    if not read.startswith(b"{"):
        return status, [{"text": read.decode()}]
    return status, [cast("Line", json.loads(line)) for line in read.split(b"\n") if line]


def last(lines: list[Line], key: str) -> Line:
    return cast("Line", lines[-1][key])


def counted(asked: list[str]) -> Mapping[str, Handled]:
    def each(name: str, handled: Handled) -> Handled:
        def run(acting: Acting, data: object) -> object:
            asked.append(name)
            return handled.run(acting, data)

        return dataclasses.replace(handled, run=run)

    return MappingProxyType({name: each(name, handled) for name, handled in HANDLED.items()})


@contextmanager
def streaming(server: HomeServer, name: str, body: object = None) -> Generator[http.client.HTTPResponse]:
    connection = http.client.HTTPConnection("127.0.0.1", server.endpoint.port, timeout=60)
    sent = json.dumps({} if body is None else body).encode()
    try:
        connection.request("POST", f"/api/{name}", sent, {"Authorization": f"Bearer {server.endpoint.token}"})
        with connection.getresponse() as response:
            yield response
    finally:
        connection.close()
