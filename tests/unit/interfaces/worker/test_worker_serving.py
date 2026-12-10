import signal
import socket
import ssl
from collections.abc import Generator
from contextlib import contextmanager
from dataclasses import replace
from pathlib import Path
from typing import cast, override

import pytest
import uvicorn
from uvicorn.protocols.http.h11_impl import H11Protocol

from sift.api.errors import InvalidRequestError, ModelUnavailableError, Problem, StoreUnavailableError
from sift.api.events import Event, Lending, Phase, PhaseDone, PhaseStarted
from sift.api.serving import ALL_INTERFACES, WORKER_PORT, MachineAddress, Served, ServeWorker, reached_at
from sift.inference.lent_ocr import LentOcr
from sift.inference.loading import Deferred
from sift.interfaces.server.handshakes import HANDSHAKE_SECONDS, SHUTDOWN_SECONDS, UNBOUND, HandshakesInTime
from sift.interfaces.server.keys import worker_key
from sift.interfaces.server.open_files import open_files_kept, raise_own_open_files
from sift.interfaces.server.serving import STOPPING_SIGNALS, bound, on_a_selector
from sift.interfaces.worker.app import REFUSED_BODY_SECONDS
from sift.interfaces.worker.serving import (
    LEND,
    Lend,
    WorkerServer,
    lend,
    lent,
    own_pages,
    rested,
)
from sift.settings import Settings
from tests.models import Hashed
from tests.serving import VERSION, unchecked_tls
from tests.unit.interfaces.server.test_connections import (
    LARGE,
    LONGEST_WAIT,
    UNHURRIED_SECONDS,
    answered_on,
    bodiless,
    closed,
    requested,
)
from tests.unit.interfaces.server.test_listening import few, only_the_one_past_the_most_closed
from tests.waits import until
from tests.workers import LOOPBACK, QUICK, FakePages, offered, started, working

HERE = ServeWorker(port=0, host=LOOPBACK)


def unheard(_event: Event) -> None:
    return None


def quick(models: Hashed | None = None) -> Lend:
    return replace(QUICK, models=offered(models or Hashed()), machine=lambda: "workstation")


def on_the_loopback(port: int, _host: str) -> socket.socket:
    return bound(port, LOOPBACK)


def test_the_worker_loads_its_models_then_says_where_and_with_which_key_it_is_reached(settings: Settings) -> None:
    models, ran, heard = Hashed(), list[WorkerServer](), list[Event]()
    how = replace(quick(models), run=ran.append, bind=on_the_loopback)
    served = lend(settings, ServeWorker(port=0, plain=True), VERSION, heard.append, how)
    (running,) = ran
    key = worker_key(settings.home)
    assert heard == [PhaseStarted(Phase.LOAD, None), PhaseDone(2), Lending("workstation", running.port, key.key)]
    assert (served, models.prepared, models.ranker_prepared) == (
        Served(f"https://workstation:{running.port}"),
        [True],
        [True],
    )
    config = running.server.config
    assert (config.ssl_certfile, config.ssl_keyfile) == (str(key.certificate), str(key.private_key))


def test_the_worker_answers_on_every_interface_of_its_machine_at_its_own_port_unless_told() -> None:
    assert (ServeWorker().host, ServeWorker().port, socket.inet_aton(ALL_INTERFACES)) == (
        ALL_INTERFACES,
        WORKER_PORT,
        bytes(4),
    )


def test_the_worker_answers_where_it_is_told_and_says_that_address(settings: Settings) -> None:
    hosts, heard = list[str](), list[Event]()

    def bound(running: WorkerServer) -> None:
        hosts.append(cast("tuple[str, int]", running.socket.getsockname())[0])

    served = lend(settings, HERE, VERSION, heard.append, replace(quick(), run=bound))
    assert (hosts, served.url.startswith(f"https://{LOOPBACK}:")) == ([LOOPBACK], True)
    assert isinstance(heard[-1], Lending)
    assert heard[-1].machine == LOOPBACK


def test_the_worker_serves_its_own_machine_s_models_even_where_it_would_send_them_elsewhere(tmp_path: Path) -> None:
    elsewhere = Settings(tmp_path, None, tmp_path, worker=MachineAddress("elsewhere", WORKER_PORT, "t", "p"))
    own = LEND.models(elsewhere)
    assert isinstance(own, Deferred)
    assert (own.model, own.reranker, own.built) == (elsewhere.embed_model, elsewhere.rerank_model, None)


def test_ctrl_c_while_the_worker_serves_stops_it_and_lets_another_start(settings: Settings) -> None:
    def interrupted(_running: WorkerServer) -> None:
        raise KeyboardInterrupt

    how = replace(quick(), run=interrupted)
    for _ in range(2):
        assert lend(settings, HERE, VERSION, unheard, how).url.startswith(f"https://{LOOPBACK}:")


def test_a_signal_to_stop_as_the_worker_starts_acts_as_ctrl_c_and_lets_another_start(settings: Settings) -> None:
    def stopped_as_it_binds(_port: int, _host: str) -> socket.socket:
        signal.raise_signal(STOPPING_SIGNALS[0])
        raise AssertionError("the worker went on starting after a signal to stop")

    before, ran = signal.getsignal(STOPPING_SIGNALS[0]), list[WorkerServer]()
    with pytest.raises(KeyboardInterrupt):
        lend(settings, HERE, VERSION, unheard, replace(quick(), bind=stopped_as_it_binds))
    lend(settings, HERE, VERSION, unheard, replace(quick(), run=ran.append))
    assert (signal.getsignal(STOPPING_SIGNALS[0]) is before, len(ran)) == (True, 1)


def test_a_server_error_comes_out_as_it_is(settings: Settings) -> None:
    def failing(_running: WorkerServer) -> None:
        raise OSError("the network went away")

    with pytest.raises(OSError, match="the network went away"):
        lend(settings, HERE, VERSION, unheard, replace(quick(), run=failing))


def test_one_worker_lends_a_home_s_models_at_a_time(settings: Settings) -> None:
    with (
        lent(settings, HERE, VERSION, unheard, quick()),
        pytest.raises(StoreUnavailableError) as refused,
    ):
        lend(settings, HERE, VERSION, unheard, quick())
    assert (refused.value.code, "sift worker" in refused.value.message) == (Problem.BUSY, True)


def test_a_port_another_program_holds_is_refused(settings: Settings) -> None:
    with socket.create_server((LOOPBACK, 0)) as taken:
        port = cast("tuple[str, int]", taken.getsockname())[1]
        with pytest.raises(InvalidRequestError, match=f"port {port} cannot be had") as refused:
            lend(settings, ServeWorker(port=port, host=LOOPBACK), VERSION, unheard, quick())
    assert refused.value.field == "port"


def test_a_worker_whose_private_key_cannot_be_read_is_refused_saying_to_make_a_new_one(settings: Settings) -> None:
    worker_key(settings.home).private_key.write_bytes(b"no key")
    with pytest.raises(StoreUnavailableError, match=r"the key in .*worker cannot be read: ") as refused:
        lend(settings, HERE, VERSION, unheard, quick())
    assert refused.value.remedy == "delete that folder: sift makes a new key, to copy to the machines that use it"


def test_the_worker_takes_no_tls_older_than_1_2(settings: Settings) -> None:
    with working(settings, Hashed()) as worker:
        tls = worker.running.server.config.ssl
        assert tls is not None
        assert tls.minimum_version == ssl.TLSVersion.TLSv1_2


def test_a_worker_whose_model_is_named_at_a_branch_is_refused_before_any_model_is_loaded(settings: Settings) -> None:
    heard = list[Event]()
    branch = replace(settings, embed_model="owner/model@main")
    how = replace(QUICK, models=LEND.models, bind=on_the_loopback)
    with pytest.raises(ModelUnavailableError, match="names main, no whole commit"):
        lend(branch, HERE, VERSION, heard.append, how)
    assert heard == []


def test_the_worker_raises_its_limit_of_open_files_and_one_lent_for_a_test_leaves_it() -> None:
    assert (LEND.open_files, Lend().open_files, QUICK.open_files) == (
        raise_own_open_files,
        open_files_kept,
        open_files_kept,
    )


def test_the_worker_raises_its_limit_of_open_files_before_it_serves(settings: Settings) -> None:
    done = list[object]()
    how = replace(quick(), run=done.append, open_files=lambda: done.append("raised"))
    lend(settings, HERE, VERSION, unheard, how)
    assert (done[0], [type(each) for each in done[1:]]) == ("raised", [WorkerServer])


def test_a_connection_that_sends_nothing_is_closed_once_the_handshake_deadline_it_was_lent_is_due(
    settings: Settings,
) -> None:
    with (
        working(settings, Hashed(), how=replace(QUICK, handshake_seconds=HANDSHAKE_SECONDS / 20)) as worker,
        socket.create_connection((LOOPBACK, worker.running.port), timeout=HANDSHAKE_SECONDS / 2) as silent,
    ):
        assert closed(silent)


def test_the_worker_closes_a_connection_past_its_most_at_once_and_keeps_those_within_it(settings: Settings) -> None:
    with working(settings, Hashed(), how=replace(QUICK, bind=few, handshake_seconds=UNHURRIED_SECONDS)) as worker:
        assert only_the_one_past_the_most_closed(worker.running.port)


def speaking(given: uvicorn.Config, http: type[H11Protocol]) -> uvicorn.Config:
    made = uvicorn.Config(
        given.app,
        http=http,
        ssl_certfile=given.ssl_certfile,
        ssl_keyfile=given.ssl_keyfile,
        log_config=None,
        lifespan="off",
    )
    made.load()
    return made


@contextmanager
def shaken(port: int) -> Generator[ssl.SSLSocket]:
    with (
        socket.create_connection((LOOPBACK, port), timeout=LONGEST_WAIT) as reached,
        unchecked_tls().wrap_socket(reached, server_hostname=LOOPBACK) as made,
    ):
        yield made


def test_a_worker_server_makes_its_connections_of_the_protocol_its_config_names(settings: Settings) -> None:
    with lent(settings, HERE, VERSION, unheard, quick()) as running:
        plain = replace(running, server=HandshakesInTime(speaking(running.server.config, H11Protocol), 1, 1))
        with started(plain), shaken(plain.port):
            assert until(lambda: len(plain.server.server_state.connections) == 1)
            assert {type(each) for each in plain.server.server_state.connections} == {H11Protocol}


def test_a_worker_server_given_no_socket_refuses_to_serve_rather_than_bind_one_itself(settings: Settings) -> None:
    with lent(settings, HERE, VERSION, unheard, quick()) as running, pytest.raises(ValueError, match=UNBOUND):
        on_a_selector(running.server.serve())


@pytest.mark.parametrize(
    "method, path, authorization, body",
    [
        ("GET", "/", "", b""),
        ("GET", "/", "Bearer wrong", b""),
        ("POST", "/embed", "", b"{}"),
        ("POST", "/rerank", "", LARGE),
        ("GET", "/embed", "", b""),
        ("GET", "/x", "", b""),
    ],
)
def test_a_connection_refused_for_want_of_the_key_is_closed_and_one_with_it_is_kept_for_the_next_request(
    settings: Settings, method: str, path: str, authorization: str, body: bytes
) -> None:
    with (
        working(settings, Hashed(), how=replace(QUICK, keep_alive_seconds=UNHURRIED_SECONDS)) as worker,
        shaken(worker.running.port) as refused,
        shaken(worker.running.port) as admitted,
    ):
        info = requested("GET", "/", f"Bearer {worker.running.key.token}")
        assert (answered_on(refused, requested(method, path, authorization, body)), closed(refused)) == (401, True)
        assert [answered_on(admitted, info) for _ in range(2)] == [200, 200]


def test_a_request_refused_for_want_of_the_key_whose_body_does_not_come_is_closed_once_the_deadline_lent_is_due(
    settings: Settings,
) -> None:
    how = replace(QUICK, keep_alive_seconds=UNHURRIED_SECONDS, refused_body_seconds=REFUSED_BODY_SECONDS / 20)
    with working(settings, Hashed(), how=how) as worker, shaken(worker.running.port) as refused:
        refused.settimeout(REFUSED_BODY_SECONDS / 2)
        assert (answered_on(refused, bodiless("/embed")), closed(refused)) == (401, True)


@pytest.mark.parametrize(
    "keep_alive_seconds, sent",
    [(UNHURRIED_SECONDS, (requested("GET", "/", ""),)), (2, ())],
    ids=["refused", "silent"],
)
def test_a_peer_that_never_reads_leaves_the_worker_once_the_close_deadline_it_was_lent_is_due(
    settings: Settings, keep_alive_seconds: int, sent: tuple[bytes, ...]
) -> None:
    how = replace(QUICK, keep_alive_seconds=keep_alive_seconds, shutdown_seconds=SHUTDOWN_SECONDS / 20)
    with working(settings, Hashed(), how=how) as worker, shaken(worker.running.port) as unread:
        assert until(lambda: len(worker.connections()) == 1)
        for each in sent:
            unread.sendall(each)
        assert until(lambda: worker.connections() == set(), SHUTDOWN_SECONDS * 3 / 4)


class AtRest(Hashed):
    @override
    def release_idle(self) -> bool:
        return True


@pytest.mark.parametrize("models_idle, pages_idle", [(True, False), (False, True), (False, False)])
def test_an_idle_worker_lets_go_of_its_models_and_its_ocr_alike(*, models_idle: bool, pages_idle: bool) -> None:
    pages = FakePages(idle=pages_idle)
    models = AtRest() if models_idle else Hashed()
    assert (rested(models, pages)(), pages.rests) == (models_idle or pages_idle, 1)


def test_a_worker_reads_scans_with_the_gpus_cuda_may_use(tmp_path: Path) -> None:
    pages = own_pages(Settings(tmp_path, None, tmp_path, gpus="1"))
    assert isinstance(pages, LentOcr)
    assert pages.gpus == "1"


@pytest.mark.parametrize("host", ["203.0.113.9", "no-such-host.invalid"])
def test_an_address_not_of_this_machine_is_refused_as_the_host_before_any_model_loads(
    settings: Settings, host: str
) -> None:
    models = Hashed()
    with pytest.raises(InvalidRequestError, match=f"{host} is no address of this machine") as refused:
        lend(settings, ServeWorker(port=0, host=host), VERSION, unheard, quick(models))
    assert (refused.value.field, models.prepared) == ("host", [])


@pytest.mark.parametrize("host, said", [("::1", "[::1]"), ("::", "workstation"), (ALL_INTERFACES, "workstation")])
def test_the_worker_says_an_ipv6_address_in_brackets_and_every_interface_as_its_machine(
    settings: Settings, host: str, said: str
) -> None:
    heard = list[Event]()

    def served_not(_running: WorkerServer) -> None:
        return None

    plain = ServeWorker(port=0, host=host, plain=True)
    served = lend(settings, plain, VERSION, heard.append, replace(quick(), run=served_not))
    assert served.url.startswith(f"https://{said}:")
    assert isinstance(heard[-1], Lending)
    assert heard[-1].machine == said


@pytest.mark.parametrize(
    "host, said", [("[::1]", "[::1]"), ("fe80::1", "[fe80::1]"), ("desk", "desk"), ("10.0.0.2", "10.0.0.2")]
)
def test_a_host_is_said_as_a_url_takes_it(host: str, said: str) -> None:
    assert reached_at(host, lambda: "workstation") == said
