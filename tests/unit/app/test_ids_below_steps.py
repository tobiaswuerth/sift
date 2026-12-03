import sys
from dataclasses import replace
from pathlib import Path

import pytest

from sift.api.collections import AddCollection, Audience
from sift.app.collections import add
from sift.app.filing import Readers
from sift.app.indexing import files_of, index_files
from sift.domain.plan.left_out import WhyLeftOut
from sift.ingest.scan import scan_one
from tests.files import junction, linked, write
from tests.homes import collection, found_ids, indexed, quiet
from tests.later import LATER, Looked

BACKSLASH = "\\"
PAIRS = (
    ("sdir/diary.md", "sdir/nope.md", WhyLeftOut.LINKED_FOLDER),
    ("sdir/DIARY.MD", "sdir/NOPE.MD", WhyLeftOut.LINKED_FOLDER),
    ("sdir/inner/deep.md", "sdir/nodir/deep.md", WhyLeftOut.LINKED_FOLDER),
    ("keptl/private.md", "keptl/third.md", WhyLeftOut.LINKED_FOLDER),
    ("sdir/x.md", "dangling/x.md", WhyLeftOut.LINKED_FOLDER),
    ("slink.md/x.md", "gone.md/x.md", WhyLeftOut.LINKED_FOLDER),
    (".hid/HIDDEN.MD", ".hid/nope.md", WhyLeftOut.PASSED_OVER),
    ("node_modules/nm.md", "node_modules/nope.md", WhyLeftOut.PASSED_OVER),
    ("ignored/ig.md", "ignored/nope.md", WhyLeftOut.RULES),
    ("ignored/IG.MD", "ignored/NOPE.MD", WhyLeftOut.RULES),
    ("plan.secret.md", "nope.secret.md", WhyLeftOut.RULES),
)


@pytest.fixture
def home(tmp_path: Path) -> Path:
    home, elsewhere, kept = tmp_path / "home", tmp_path / "elsewhere", tmp_path / "kept"
    write(elsewhere / "diary.md", "Note: outsideword.\n")
    write(elsewhere / "inner" / "deep.md", "Note: outsideword, deeper.\n")
    write(kept / "private.md", "Note: keptword.\n")
    files = {
        "note.md": "Note: public.\n",
        ".hid/hidden.md": "Note: hiddenword.\n",
        "node_modules/nm.md": "Note: hiddenword.\n",
        "ignored/ig.md": "Note: hiddenword.\n",
        "plan.secret.md": "Note: hiddenword.\n",
        "a.draft.md": "Note: hiddenword.\n",
        ".siftignore": "ignored/\n*.secret.md\n*.draft.md\n",
    }
    collection(tmp_path, home, "open", files)
    linked(tmp_path / "open" / "sdir", str(elsewhere), folder=True)
    linked(tmp_path / "open" / "keptl", str(kept), folder=True)
    linked(tmp_path / "open" / "slink.md", str(elsewhere / "diary.md"))
    linked(tmp_path / "open" / "gone.md", str(elsewhere / "none.md"))
    linked(tmp_path / "open" / "dangling", str(elsewhere / "nowhere"), folder=True)
    add(home, AddCollection(str(kept), agents=False))
    indexed(home)
    return home


def reindexed(home: Path, given: str, readers: Readers = LATER) -> list[tuple[str, str, str | None]]:
    result = index_files(home, files_of(home, (given,), Audience.AGENTS), quiet, readers=readers)
    return [(each.id, each.state, each.note) for one in result.collections for each in one.named]


@pytest.mark.parametrize("there, nowhere, why", PAIRS)
def test_a_file_below_a_step_sift_does_not_take_is_left_out_as_named_without_a_look_below_it(
    home: Path, there: str, nowhere: str, why: WhyLeftOut
) -> None:
    for relative in (there, nowhere):
        looked = Looked()
        assert reindexed(home, f"open/{relative}", replace(LATER, present=looked)) == [
            (f"open/{relative}", "left out", why)
        ]
        assert looked.asked == []
    assert (found_ids(home, "outsideword"), found_ids(home, "keptword"), found_ids(home, "hiddenword")) == (
        [],
        ["kept/private.md"],
        [],
    )


def test_a_link_in_the_folder_to_a_file_outside_is_answered_alike_whether_or_not_its_target_exists(
    home: Path,
) -> None:
    answers = [reindexed(home, f"open/{name}") for name in ("slink.md", "gone.md")]
    assert answers == [[(f"open/{name}", "left out", WhyLeftOut.OUTSIDE)] for name in ("slink.md", "gone.md")]
    assert found_ids(home, "outsideword") == []


def test_a_link_in_the_folder_to_a_folder_outside_is_answered_alike_whether_or_not_its_target_exists(
    home: Path,
) -> None:
    answers = [reindexed(home, f"open/{name}") for name in ("sdir", "dangling")]
    assert answers == [[(f"open/{name}", "left out", None)] for name in ("sdir", "dangling")]


def test_a_step_named_in_another_case_is_judged_by_the_name_its_folder_lists(home: Path, tmp_path: Path) -> None:
    caseless = (tmp_path / "open" / "NODE_MODULES").exists()
    for name in ("NM.MD", "NOPE.MD"):
        looked = Looked()
        answer = reindexed(home, f"open/NODE_MODULES/{name}", replace(LATER, present=looked))
        passed_over = [(f"open/node_modules/{name}", "left out", WhyLeftOut.PASSED_OVER)]
        assert (answer, looked.asked == []) == (
            (passed_over, True) if caseless else ([(f"open/NODE_MODULES/{name}", "missing", None)], False)
        )


def test_a_step_written_with_the_separator_only_windows_reads_is_judged_as_a_step_there(home: Path) -> None:
    windows = sys.platform == "win32"
    for name in ("diary.md", "nope.md"):
        looked = Looked()
        answer = reindexed(home, f"open/sdir{BACKSLASH}{name}", replace(LATER, present=looked))
        linked_folder = [(f"open/sdir/{name}", "left out", WhyLeftOut.LINKED_FOLDER)]
        named = [(f"open/sdir{BACKSLASH}{name}", "missing", None)]
        assert (answer, looked.asked == []) == ((linked_folder, True) if windows else (named, False))


@pytest.mark.parametrize(
    "there, nowhere",
    [
        ("A.DRAFT.MD", "B.DRAFT.MD"),
        ("a.draft.md.", "b.draft.md."),
        ("a.draft.md ", "b.draft.md "),
        ("a.draft.md::$DATA", "b.draft.md::$DATA"),
        ("a.draft.md:s.md", "b.draft.md:s.md"),
    ],
)
def test_a_file_the_rules_leave_out_answers_alike_in_any_spelling_windows_reads_as_its_name(
    home: Path, there: str, nowhere: str
) -> None:
    looked = {name: Looked() for name in (there, nowhere)}
    answers = {
        name: [
            (id_.replace(name, "NAME"), state, note)
            for id_, state, note in reindexed(home, f"open/{name}", replace(LATER, present=seen))
        ]
        for name, seen in looked.items()
    }
    assert answers[there] == answers[nowhere]
    windows = sys.platform == "win32"
    assert not windows or [seen.asked for seen in looked.values()] == [[], []]
    assert found_ids(home, "hiddenword") == []


@pytest.mark.skipif(sys.platform != "win32", reason="junctions are Windows'")
def test_nothing_below_a_junction_in_the_folder_is_read_or_looked_at(home: Path, tmp_path: Path) -> None:
    junction(tmp_path / "open" / "junc", tmp_path / "elsewhere")
    for name in ("diary.md", "nope.md", "inner/deep.md"):
        scanned = scan_one(tmp_path / "open", f"junc/{name}")
        assert (scanned.found.files, scanned.why[f"junc/{name}"]) == ({}, WhyLeftOut.LINKED_FOLDER)
        looked = Looked()
        answer = reindexed(home, f"open/junc/{name}", replace(LATER, present=looked))
        assert (answer, looked.asked) == ([(f"open/junc/{name}", "left out", WhyLeftOut.LINKED_FOLDER)], [])
    assert found_ids(home, "outsideword") == []
