import socket
import sys
from pathlib import Path
from typing import cast

import pytest

from sift.api.collections import AddCollection
from sift.api.documents import GetDocuments, WantedDocument
from sift.api.errors import StoreUnavailableError
from sift.api.events import Event, Sharing
from sift.api.serving import ALL_INTERFACES, ServeHome
from sift.api.sharing import ShareCollections, UnshareCollections
from sift.api.wire import encoded
from sift.app.collections import add
from sift.app.sharing import share, unshare
from sift.interfaces.server.endpoint import ThisSift
from sift.interfaces.server.keys import sharing_key
from sift.interfaces.server.serving import HomeServer, Serve, bound, serve
from sift.remote.pinned import fingerprint
from sift.settings import Settings
from tests.files import write
from tests.homes import indexed
from tests.serving import VERSION, Line, asked, last, running, shared_asked, unchecked_tls
from tests.waits import until

LOOPBACK = "127.0.0.1"
NOTES = {"robots.md": "# Robots\n\nA robot vacuum broke.\n"}
DIARY = {"monday.md": "# Monday\n\nThe robot broke again.\n"}


@pytest.fixture
def home(settings: Settings, tmp_path: Path) -> Path:
    for name, files in (("notes", NOTES), ("diary", DIARY)):
        for path, text in files.items():
            write(tmp_path / name / path, text)
        add(settings.home, AddCollection(str(tmp_path / name)))
    indexed(settings.home)
    share(settings.home, ShareCollections(("notes",)))
    return settings.home


def got(*ids: str) -> object:
    return encoded(GetDocuments(tuple(WantedDocument(each) for each in ids)))


def held(lines: list[Line], key: str) -> list[Line]:
    return cast("list[Line]", last(lines, "answer")[key])


def found_ids(lines: list[Line]) -> list[object]:
    return [each["id"] for each in held(lines, "found")]


@pytest.mark.usefixtures("home")
def test_a_home_answers_other_machines_only_when_given_an_address(settings: Settings) -> None:
    with running(settings) as server:
        assert server.shared is None


@pytest.mark.usefixtures("home")
def test_another_machine_with_the_key_reads_the_shared_collections_alone(settings: Settings) -> None:
    with running(settings, host=LOOPBACK) as server:
        status, lines = shared_asked(server, "get", got("notes/robots.md", "diary/monday.md"))
        assert (status, found_ids(lines)) == (200, ["notes/robots.md"])
        (unread,) = held(lines, "not_read")
        assert unread["message"] == "no note or document 'diary/monday.md'"
        assert "diary" not in str(unread["remedy"])


def test_unsharing_hides_a_collection_from_other_machines_at_once(settings: Settings, home: Path) -> None:
    with running(settings, host=LOOPBACK) as server:
        unshare(home, UnshareCollections(("notes",)))
        status, lines = shared_asked(server, "get", got("notes/robots.md"))
        assert (status, found_ids(lines)) == (200, [])


@pytest.mark.usefixtures("home")
def test_another_machine_without_the_key_is_refused_and_the_keys_stay_apart(settings: Settings) -> None:
    with running(settings, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        for wrong in ("", "Bearer nope", f"Bearer {server.endpoint.token}"):
            assert shared_asked(server, "get", got("notes/robots.md"), authorization=wrong)[0] == 401
        assert asked(server, "get", got("notes/robots.md"), authorization=f"Bearer {shared.key.token}")[0] == 401


@pytest.mark.usefixtures("home")
def test_other_machines_are_answered_no_command_that_writes_or_shows_a_folder(settings: Settings) -> None:
    with running(settings, host=LOOPBACK) as server:
        for name in ("add", "rm", "move", "index", "embed", "status", "share", "unshare", "jobs", "activate"):
            assert shared_asked(server, name, {})[0] == 404, name


def test_a_collection_kept_from_agents_is_kept_from_the_agents_of_other_machines(
    settings: Settings, home: Path, tmp_path: Path
) -> None:
    write(tmp_path / "secret" / "plan.md", "# Plan\n\nThe plan.\n")
    add(home, AddCollection(str(tmp_path / "secret"), agents=False))
    indexed(home)
    share(home, ShareCollections(("secret",)))
    with running(settings, host=LOOPBACK) as server:
        assert found_ids(shared_asked(server, "get", got("secret/plan.md"))[1]) == ["secret/plan.md"]
        assert found_ids(shared_asked(server, "get", got("secret/plan.md"), audience="agents")[1]) == []
        assert found_ids(shared_asked(server, "get", got("diary/monday.md"), audience="agents")[1]) == []
        assert shared_asked(server, "get", got("secret/plan.md"), audience="robots")[0] == 400


@pytest.mark.usefixtures("home")
def test_the_key_names_the_certificate_other_machines_are_shown(settings: Settings) -> None:
    with running(settings, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        reached = socket.create_connection((LOOPBACK, shared.port), timeout=30)
        with unchecked_tls().wrap_socket(reached, server_hostname=LOOPBACK) as made:
            shown = made.getpeercert(binary_form=True)
        assert shown is not None
        assert shared.key.pin == fingerprint(shown)
        assert shared.key.key == f"{shared.key.token}.{shared.key.pin}"


def sharing_said(settings: Settings, host: str) -> tuple[list[Event], list[str], HomeServer]:
    said, ran, hosts = list[Event](), list[HomeServer](), list[str]()

    def on_loopback(port: int, given: str) -> socket.socket:
        hosts.append(given)
        return bound(port, LOOPBACK)

    how = Serve(ran.append, bind=on_loopback, machine=lambda: "laptop")
    serve(
        settings,
        ServeHome(port=0, host=host, share_port=0, plain=True),
        ThisSift(lambda: VERSION, sys.platform),
        said.append,
        how,
    )
    return said, hosts, ran[0]


@pytest.mark.usefixtures("home")
def test_serve_says_how_other_machines_connect_naming_this_machine_when_it_answers_on_every_address(
    settings: Settings,
) -> None:
    for host, named in ((ALL_INTERFACES, "laptop"), ("::", "laptop"), (LOOPBACK, LOOPBACK), ("::1", "[::1]")):
        said, hosts, running = sharing_said(settings, host)
        shared = running.shared
        assert shared is not None
        assert (said[1:], hosts) == ([Sharing(named, shared.port, shared.key.key)], [LOOPBACK, host])


@pytest.mark.usefixtures("home")
def test_a_home_whose_key_for_other_machines_cannot_be_read_says_how_to_make_a_new_one(settings: Settings) -> None:
    sharing_key(settings.home).private_key.write_bytes(b"no key")
    with pytest.raises(StoreUnavailableError, match=r"the key in .*sharing cannot be read: ") as refused:
        sharing_said(settings, LOOPBACK)
    assert refused.value.remedy == "delete that folder: sift makes a new key, to copy to the machines that use it"


@pytest.mark.usefixtures("home")
def test_a_home_whose_answering_of_other_machines_ends_ends_too(settings: Settings) -> None:
    with running(settings, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        shared.server.should_exit = True
        assert until(lambda: server.server.should_exit), "the home process went on without answering other machines"
