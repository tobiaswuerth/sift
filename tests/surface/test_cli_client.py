import dataclasses
import io
import json
import sys
from pathlib import Path
from types import MappingProxyType
from typing import cast

import pytest

from sift.api.serving import MachineAddress
from sift.domain.text.scans import OcrSetting
from sift.interfaces.cli.entries import ENTRIES
from sift.interfaces.cli.main import STOPPED_WATCHING, Host, run
from sift.interfaces.server.serving import SERVE
from sift.settings import Settings
from tests.serving import counted, home_of, older_shown, replaced_noted, running, version_asked
from tests.surface.commands import indexed_notes

NEWLINE = "\n"
THIS = "9.9.9"
ASKED = (
    ("status",),
    ("status", "--json"),
    ("get", "notes/rl.md"),
    ("get", "notes/none.md"),
    ("search", "reward"),
    ("search", "reward", "--json"),
    ("search", "reward", "-k", "0"),
    ("links", "rl"),
    ("unresolved",),
    ("deactivate", "notes"),
    ("activate", "notes"),
    ("mentions", "brush"),
    ("similar", "notes/rl.md"),
    ("similar", "notes/rl.md", "--json"),
    ("get", "notes/none.md", "--json"),
)
WRITES = (
    ("add", "../more", "--name", "more"),
    ("share", "more"),
    ("unshare", "more", "--json"),
    ("connect", "laptop", "http://laptop:8767"),
    ("disconnect", "laptop", "--json"),
    ("index", "more"),
    ("index", "--file", "../more/m.md"),
    ("move", "more", "kept", "--json"),
    ("rm", "more", "--json"),
    ("rm", "none", "--json"),
    ("add", "../more/m.md", "--json"),
)
NOT_COMPARED = MappingProxyType(
    {
        "serve": "it starts the home process",
        "ui": "it opens the home process's pages in the browser",
        "jobs": "it asks the home process alone",
        "top": "it watches the home process alone",
        "worker": "it lends this machine's models to others, beside any home process",
        "bench": "it measures searches in its own process",
        "import": "it reads a home of sift 1.x in its own process",
        "embed": "it needs models",
        "vsearch": "it needs models",
        "query": "it needs models",
    }
)


def _still() -> float:
    return 0.0


def _stopped() -> float:
    raise KeyboardInterrupt


def ran(settings: Settings, *argv: str) -> tuple[int, str, str]:
    out, err = io.StringIO(), io.StringIO()
    code = run(argv, settings, out, err, Host(clock=_still))
    return code, out.getvalue(), err.getvalue()


def test_a_command_sent_to_the_home_process_is_answered_as_it_is_alone(settings: Settings, notes: Path) -> None:
    (notes / "arm.md").write_text("# Arm\n\nThe arm holds a brush.\n", encoding="utf-8")
    indexed_notes(settings, notes)
    assert ran(settings, "index")[0] == 0
    alone = [ran(settings, *argv) for argv in ASKED]
    asked = list[str]()
    with running(settings, counted(asked)):
        served = [ran(settings, *argv) for argv in ASKED]
    assert served == alone
    assert asked == [
        *("status", "status", "get", "get", "search", "links", "unresolved", "deactivate", "activate"),
        *("mentions", "similar", "similar", "get"),
    ]
    assert [code for code, _, _ in alone] == [0, 0, 0, 1, 0, 0, 2, 0, 0, 0, 0, 0, 1, 1, 1]


def _homeless(home: Path, said: str) -> str:
    whole = str(home.resolve())
    return said.replace(json.dumps(whole)[1:-1], "<home>").replace(whole, "<home>")


def _seen_from(home: Path, done: tuple[int, str, str]) -> tuple[int, str, str]:
    code, out, err = done
    return code, _homeless(home, out), _homeless(home, err)


def test_writes_from_another_folder_are_answered_served_as_alone(settings: Settings, tmp_path: Path) -> None:
    (tmp_path / "more").mkdir()
    (tmp_path / "more" / "m.md").write_text("# More\n\nMore notes.\n", encoding="utf-8")
    alone, served = (dataclasses.replace(settings, home=tmp_path / name) for name in ("alone", "served"))
    said_alone = [_seen_from(alone.home, ran(alone, *argv)) for argv in WRITES]
    asked = list[str]()
    with running(served, counted(asked)):
        said_served = [_seen_from(served.home, ran(served, *argv)) for argv in WRITES]
    assert said_served == said_alone
    assert asked == ["add", "share", "unshare", "connect", "disconnect", "index", "index", "move", "rm", "rm", "add"]
    assert [code for code, _, _ in said_alone] == [0, 0, 0, 2, 1, 0, 0, 0, 0, 1, 2]


def test_every_command_is_compared_served_and_alone_or_says_why_not() -> None:
    compared = {argv[0] for argv in (*ASKED, *WRITES)}
    assert (compared | NOT_COMPARED.keys(), compared & NOT_COMPARED.keys()) == (set(ENTRIES), set())


def test_a_failure_of_the_system_is_said_alike_served_and_alone(
    settings: Settings, notes: Path, tmp_path: Path
) -> None:
    indexed_notes(settings, notes)
    (tmp_path / "a.txt").write_text("not a folder\n", encoding="utf-8")
    (tmp_path / "other").mkdir()
    store = str(tmp_path / "a.txt" / "other.sqlite")
    argvs = [
        ("add", str(tmp_path / "other"), "--store", store),
        ("add", str(tmp_path / "other"), "--store", store, "--json"),
    ]
    alone = [ran(settings, *argv) for argv in argvs]
    with running(settings):
        served = [ran(settings, *argv) for argv in argvs]
    assert served == alone
    assert ([code for code, _, _ in alone], '"kind": "os"' in alone[1][1]) == ([1, 1], True)


def test_an_index_sent_to_the_home_process_says_its_progress_as_it_does_alone(
    settings: Settings, notes: Path, tmp_path: Path
) -> None:
    served = dataclasses.replace(settings, home=tmp_path / "served")
    indexed_notes(settings, notes)
    assert ran(served, "add", str(notes))[0] == 0
    alone, asked = ran(settings, "index"), list[str]()
    with running(served, counted(asked)):
        assert ran(served, "index") == alone
    assert (asked, "done  +2  ~0  -0" in alone[2]) == (["index"], True)


@pytest.mark.parametrize(
    "contract, spoken, platform",
    [
        ((1, 0), "1.0", "win32"),
        ((2, 0), "2.0", "linux"),
        ((2, 0), "2.0", "darwin"),
        ((3, 0), "3.0", "win32"),
        ((), "none", "linux"),
        ((2, 1), None, "darwin"),
        ((2, 9), None, "win32"),
    ],
)
def test_a_home_process_whose_answers_this_sift_cannot_read_is_refused_saying_how_to_stop_it(
    settings: Settings, notes: Path, contract: tuple[int, ...], spoken: str | None, platform: str
) -> None:
    indexed_notes(settings, notes)
    alone = ran(settings, "status")
    out, err, asked = io.StringIO(), io.StringIO(), list[str]()
    with home_of(settings, contract) as server:
        code = run(("status",), settings, out, err, Host(platform=platform, version=version_asked(asked, THIS)))
    found = (code, out.getvalue(), err.getvalue(), asked)
    refused = (1, "", older_shown(server.endpoint, spoken or "", platform, THIS), [THIS])
    assert found == ((*alone, []) if spoken is None else refused)


def test_the_refusal_of_a_home_process_of_an_older_contract_is_coded_as_a_store_unavailable(settings: Settings) -> None:
    with home_of(settings):
        code, out, _ = ran(settings, "status", "--json")
    error = cast("dict[str, object]", json.loads(out)["error"])
    assert (code, error["kind"], error["code"]) == (1, "store_unavailable", "store_unavailable")


def test_a_setting_the_home_process_does_not_share_is_noted(settings: Settings, notes: Path) -> None:
    indexed_notes(settings, notes)
    off = dataclasses.replace(settings, ocr=OcrSetting.OFF)
    alone = ran(settings, "status")
    with running(off):
        noted = [ran(each, "status") for each in (settings, dataclasses.replace(off, gpus="0"), off)]
    fix = "  fix  stop sift serve to use yours, or start it again with them" + NEWLINE
    assert noted == [
        (alone[0], alone[1], " note  the home process uses SIFT_OCR=off" + NEWLINE + fix + alone[2]),
        (alone[0], alone[1], " note  the home process uses CUDA_VISIBLE_DEVICES unset" + NEWLINE + fix + alone[2]),
        alone,
    ]


def test_a_worker_the_home_process_sends_work_to_is_noted_without_its_key(settings: Settings, notes: Path) -> None:
    indexed_notes(settings, notes)
    elsewhere = dataclasses.replace(settings, worker=MachineAddress("workstation", 8766, "s3cret", "p1n"))
    alone = ran(settings, "status")
    with running(elsewhere):
        noted = ran(settings, "status")
    fix = "  fix  stop sift serve to use yours, or start it again with them" + NEWLINE
    said = " note  the home process uses SIFT_WORKER=https://workstation:8766" + NEWLINE
    assert noted == (alone[0], alone[1], said + fix + alone[2])


def test_a_home_process_whose_sift_was_updated_since_it_started_says_so_with_every_command(
    settings: Settings, notes: Path, tmp_path: Path
) -> None:
    indexed_notes(settings, notes)
    alone = [ran(settings, *argv) for argv in (("status",), ("status", "--json"))]
    installed = tmp_path / "METADATA"
    installed.write_bytes(b"")
    with running(settings, how=dataclasses.replace(SERVE, installed=lambda: installed)) as server:
        kept = [ran(settings, *argv) for argv in (("status",), ("status", "--json"))]
        installed.unlink()
        told = [ran(settings, *argv) for argv in (("status",), ("status", "--json"))]
    said, fix = replaced_noted(server.endpoint, sys.platform)
    noted = f" note  {said}{NEWLINE}  fix  {fix}{NEWLINE}"
    assert (kept, told) == (alone, [(code, out, noted + err) for code, out, err in alone])


def test_an_interrupt_while_watching_a_served_move_says_it_goes_on(settings: Settings, notes: Path) -> None:
    indexed_notes(settings, notes)
    with running(settings):
        out, err = io.StringIO(), io.StringIO()
        assert run(("move", "notes", str(settings.cwd / "elsewhere")), settings, out, err, Host(clock=_stopped)) == 130
    assert (out.getvalue(), err.getvalue()) == ("", STOPPED_WATCHING + NEWLINE)


def test_an_interrupt_while_watching_the_home_process_leaves_the_command_to_it(settings: Settings, notes: Path) -> None:
    indexed_notes(settings, notes)
    with running(settings):
        out, err = io.StringIO(), io.StringIO()
        assert run(("index",), settings, out, err, Host(clock=_stopped)) == 130
        assert (out.getvalue(), err.getvalue()) == ("", STOPPED_WATCHING + NEWLINE)
        again = ran(settings, "index")
    assert (again[0], "done  +0  ~0  -0" in again[2]) == (0, True)
