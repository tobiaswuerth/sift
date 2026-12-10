import json
from pathlib import Path
from typing import cast

from sift.settings import Settings
from tests.surface.commands import ran


def added(settings: Settings, tmp_path: Path, *names: str) -> None:
    for name in names:
        (tmp_path / name).mkdir()
        (tmp_path / name / "a.md").write_text("# A\n", encoding="utf-8")
        assert ran(settings, "add", str(tmp_path / name))[0] == 0


def test_sharing_a_collection_says_who_may_search_it_and_again_that_it_is_already(
    settings: Settings, tmp_path: Path
) -> None:
    added(settings, tmp_path, "notes")
    code, _, err = ran(settings, "share", "notes")
    assert (code, err.split()) == (0, ["on", "notes:", *SHARED.split()])
    assert ran(settings, "share", "notes")[2].split() == ["kept", "notes:", "shared", "already"]
    code, out, _ = ran(settings, "unshare", "notes", "--json")
    assert (code, json.loads(out)) == (0, {"shared": False, "changed": ["notes"], "already": []})
    assert ran(settings, "share", "notes")[0] == 0
    assert ran(settings, "unshare", "notes")[2].split() == ["off", "notes:", "shared", "no", "more"]


def test_status_has_a_shared_column_once_a_collection_is_shared(settings: Settings, tmp_path: Path) -> None:
    added(settings, tmp_path, "diary", "notes")
    assert "shared" not in ran(settings, "status")[1].splitlines()[0].split()
    assert ran(settings, "share", "diary")[0] == 0
    header, *rows = ran(settings, "status")[1].splitlines()[:3]
    assert header.split()[-1] == "shared"
    assert [row.split()[-1] for row in rows] == ["yes", "no"]
    shown = cast("dict[str, list[dict[str, object]]]", json.loads(ran(settings, "status", "--json")[1]))
    assert [(one["name"], one["shared"]) for one in shown["collections"]] == [("diary", True), ("notes", False)]


def test_sharing_a_collection_that_does_not_exist_names_those_that_do(settings: Settings, tmp_path: Path) -> None:
    added(settings, tmp_path, "notes")
    code, _, err = ran(settings, "share", "nope")
    assert code != 0
    assert "no collection is named 'nope'" in err
    assert "the collections are: notes" in err


SHARED = "shared with the machines that connect to this home (sift serve --host)"
