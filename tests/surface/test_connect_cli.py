import dataclasses
import json
from pathlib import Path
from typing import cast

import pytest

from sift.api.collections import AddCollection
from sift.api.sharing import ShareCollections
from sift.app.collections import add
from sift.app.sharing import share
from sift.settings import Settings
from tests.files import write
from tests.homes import indexed
from tests.serving import running
from tests.surface.commands import ran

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
        ("lap:top", "https://t.p@laptop:8767", "is no machine name"),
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
