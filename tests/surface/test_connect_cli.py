import dataclasses
import json
from pathlib import Path
from typing import cast

import pytest

from sift.api.collections import AddCollection
from sift.api.embedding import EmbedCollections
from sift.api.sharing import ShareCollections
from sift.app.collections import add
from sift.app.embedding import embed
from sift.app.sharing import share
from sift.settings import Settings
from tests.files import write
from tests.homes import indexed, quiet
from tests.models import Hashed
from tests.serving import asked, running
from tests.surface.commands import ran
from tests.unit.interfaces.server.test_agents import result

LOOPBACK = "127.0.0.1"
type Answer = dict[str, object]


@pytest.fixture
def there(settings: Settings, tmp_path: Path) -> Settings:
    home = tmp_path / "there"
    for name, text in (("notes", "# Robots\n\nA robot vacuum broke.\n"), ("diary", "# Monday\n\nIt broke again.\n")):
        write(tmp_path / "far" / name / "a.md", text)
        add(home, AddCollection(str(tmp_path / "far" / name)))
    indexed(home)
    share(home, ShareCollections(("notes",)))
    return dataclasses.replace(settings, home=home)


def answered(settings: Settings, *argv: str) -> tuple[int, Answer]:
    code, out, _ = ran(settings, *argv, "--json")
    return code, cast("Answer", json.loads(out))


def test_connecting_to_a_home_that_shares_lists_what_it_shares_and_status_shows_it(
    settings: Settings, there: Settings
) -> None:
    with running(there, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        url = f"https://{LOOPBACK}:{shared.port}"
        code, connected = answered(settings, "connect", "laptop", f"https://{shared.key.key}@{LOOPBACK}:{shared.port}")
        assert (code, connected["name"], connected["url"]) == (0, "laptop", url)
        assert [one["name"] for one in cast("list[Answer]", connected["collections"])] == ["notes"]
        code, status = answered(settings, "status")
        (machine,) = cast("list[Answer]", status["machines"])
        assert (code, machine["name"], machine["url"], machine["problem"]) == (0, "laptop", url, None)
        assert [one["name"] for one in cast("list[Answer]", machine["collections"])] == ["notes"]
        assert shared.key.token not in json.dumps(status)
        write(settings.cwd / "mine" / "a.md", "# Mine\n")
        assert ran(settings, "add", str(settings.cwd / "mine"))[0] == 0
        assert answered(settings, "status", "mine")[1]["machines"] == []
    code, status = answered(settings, "status")
    (machine,) = cast("list[Answer]", status["machines"])
    assert (code, machine["collections"]) == (1, [])
    assert "laptop" in str(cast("Answer", machine["problem"])["message"])
    assert answered(settings, "disconnect", "laptop") == (0, {"name": "laptop"})
    assert answered(settings, "status")[1]["machines"] == []


def test_connecting_with_a_wrong_key_says_so_and_keeps_nothing(settings: Settings, there: Settings) -> None:
    with running(there, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        wrong = f"https://nope.{shared.key.pin}@{LOOPBACK}:{shared.port}"
        code, _, err = ran(settings, "connect", "laptop", wrong)
        assert code != 0
        assert "refuses the key" in err
    assert answered(settings, "status")[1]["machines"] == []


@pytest.mark.parametrize(
    "name, address, said",
    [
        ("laptop", "http://laptop:8767", "is no address"),
        ("laptop", "https://laptop:8767", "is no address"),
        ("laptop", "https://t\N{EN DASH}x.p@laptop:8767", "is no address"),
        ("lap:top", "https://t.p@laptop:8767", "is no machine name"),
        ("l" * 101, "https://t.p@laptop:8767", "a machine name of 101 characters is too long"),
    ],
)
def test_connecting_by_a_wrong_name_or_address_says_what_is_wrong(
    settings: Settings, name: str, address: str, said: str
) -> None:
    code, _, err = ran(settings, "connect", name, address)
    assert (code, said in err) == (2, True)


def test_disconnecting_a_machine_never_connected_says_so(settings: Settings) -> None:
    code, _, err = ran(settings, "disconnect", "laptop")
    assert code != 0
    assert "no machine is connected as 'laptop'" in err


def test_connecting_and_disconnecting_say_so_in_words(settings: Settings, there: Settings) -> None:
    with running(there, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        url = f"https://{LOOPBACK}:{shared.port}"
        code, _, err = ran(settings, "connect", "laptop", f"https://{shared.key.key}@{LOOPBACK}:{shared.port}")
        assert (code, err.split()) == (0, ["on", "laptop:", f"{url},", "sharing", "notes"])
        status = ran(settings, "status")[1].split("\n")
        assert [line.split()[:2] for line in status if line.startswith("laptop:")] == [["laptop:notes", url]]
    assert ran(settings, "disconnect", "laptop") == (0, "", "  off  laptop: searched no more\n")


def test_a_search_finds_in_what_a_connected_machine_shares_and_get_and_related_read_it_there(
    settings: Settings, there: Settings, tmp_path: Path
) -> None:
    far = tmp_path / "far"
    with running(there, host=LOOPBACK) as server:
        shared = server.shared
        assert shared is not None
        assert ran(settings, "connect", "laptop", f"https://{shared.key.key}@{LOOPBACK}:{shared.port}")[0] == 0
        code, found = answered(settings, "search", "robot")
        hits = cast("list[Answer]", found["hits"])
        assert (code, [(one["id"], one["collection"]) for one in hits]) == (0, [("laptop:notes/a.md", "laptop:notes")])
        code, read = answered(settings, "get", "laptop:notes/a.md")
        (document,) = cast("list[Answer]", read["found"])
        assert (code, document["id"], "robot vacuum" in str(document["text"])) == (0, "laptop:notes/a.md", True)
        assert ran(settings, "deactivate", "laptop:notes")[0] == 0
        assert answered(settings, "search", "robot")[1]["hits"] == []
        write(far / "notes" / "b.md", "# Vacuum\n\nThe robot vacuum works again, see [[a]].\n")
        indexed(there.home)
        embed(there.home, EmbedCollections(), quiet, Hashed())
        code, refused = answered(settings, "similar", "laptop:notes/a.md")
        assert (code, cast("Answer", refused["error"])["code"]) == (2, "inactive_collection")
        assert ran(settings, "activate", "laptop:notes")[0] == 0
        code, alike = answered(settings, "similar", "laptop:notes/a.md")
        assert (code, [one["id"] for one in cast("list[Answer]", alike["hits"])]) == (0, ["laptop:notes/b.md"])
        code, refused = answered(settings, "mentions", "laptop:notes/a.md")
        assert (code, "too short" in str(cast("Answer", refused["error"])["message"])) == (2, True)
        code, linked = answered(settings, "links", "laptop:notes/b.md")
        assert (code, linked["id"], cast("list[Answer]", linked["out"])[0]["id"]) == (
            0,
            "laptop:notes/b.md",
            "laptop:notes/a.md",
        )
        assert ran(settings, "deactivate", "laptop:notes")[0] == 0
    code, inactive = answered(settings, "search", "robot", "--collection", "laptop:notes")
    assert (code, cast("Answer", inactive["error"])["code"]) == (2, "inactive_collection")
    code, found = answered(settings, "search", "robot")
    (away,) = cast("list[Answer]", found["unsearched"])
    assert (code, found["hits"], away["collection"], away["code"]) == (1, [], "laptop", "machine_unavailable")


def test_an_agent_searching_through_the_home_process_finds_what_other_machines_share_with_agents(
    settings: Settings, there: Settings, tmp_path: Path
) -> None:
    write(tmp_path / "far" / "private" / "b.md", "# Robot diary\n\nMy robot is lonely.\n")
    add(there.home, AddCollection(str(tmp_path / "far" / "private"), agents=False))
    indexed(there.home)
    share(there.home, ShareCollections(("private",)))
    asking = {"name": "search", "arguments": {"query": "robot", "mode": "keyword"}}
    with running(there, host=LOOPBACK) as far:
        shared = far.shared
        assert shared is not None
        assert ran(settings, "connect", "laptop", f"https://{shared.key.key}@{LOOPBACK}:{shared.port}")[0] == 0
        write(settings.cwd / "mine" / "c.md", "# My robot\n\nA robot of mine.\n")
        assert ran(settings, "add", str(settings.cwd / "mine"))[0] == 0
        assert ran(settings, "index")[0] == 0
        with running(settings) as server:
            called = result(server, "tools/call", asking)
            people = asked(server, "search", {"query": "robot"})[1]
    hits = cast("list[Answer]", cast("Answer", called["structuredContent"])["hits"])
    assert sorted(str(one["id"]) for one in hits) == ["laptop:notes/a.md", "mine/c.md"]
    assert "laptop:private/b.md" in json.dumps(people)


def test_the_home_process_answers_each_search_anew_from_the_machines_it_is_connected_to(
    settings: Settings, there: Settings, tmp_path: Path
) -> None:
    with running(there, host=LOOPBACK) as far:
        shared = far.shared
        assert shared is not None
        assert ran(settings, "connect", "laptop", f"https://{shared.key.key}@{LOOPBACK}:{shared.port}")[0] == 0
        with running(settings) as server:
            before = asked(server, "search", {"query": "robot"})[1]
            write(tmp_path / "far" / "notes" / "b.md", "# Robot arm\n\nThe robot arm works.\n")
            indexed(there.home)
            after = asked(server, "search", {"query": "robot"})[1]
    assert "laptop:notes/b.md" not in json.dumps(before)
    assert "laptop:notes/b.md" in json.dumps(after)


def test_a_collection_another_machine_does_not_share_is_neither_deactivated_nor_activated(
    settings: Settings, there: Settings
) -> None:
    with running(there, host=LOOPBACK) as far:
        shared = far.shared
        assert shared is not None
        assert ran(settings, "connect", "laptop", f"https://{shared.key.key}@{LOOPBACK}:{shared.port}")[0] == 0
        for command in ("deactivate", "activate"):
            code, _, err = ran(settings, command, "laptop:nope")
            assert (code, "laptop shares no collection named 'nope'" in err) == (1, True)
        assert ran(settings, "deactivate", "laptop:NOTES")[0] == 0
        assert ran(there, "unshare", "notes")[0] == 0
        assert answered(settings, "activate", "laptop:notes")[1]["changed"] == ["laptop:notes"]
