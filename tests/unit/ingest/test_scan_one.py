from pathlib import Path

from sift.domain.plan.ignore import ignore_of
from sift.domain.plan.left_out import WhyLeftOut
from sift.ingest.scan import Reach, scan_one
from tests.files import write


def test_one_file_named_is_found_as_the_scan_finds_it(tmp_path: Path) -> None:
    write(tmp_path / "notes" / "sub" / "a.md", "# A\n")
    scanned = scan_one(tmp_path / "notes", "sub/a.md")
    assert list(scanned.found.files) == ["sub/a.md"]
    assert "sub/a.md" in scanned.identities


def test_a_file_in_a_folder_the_scan_passes_over_is_not_found(tmp_path: Path) -> None:
    for folder in (".git", "node_modules", "kept"):
        write(tmp_path / "notes" / folder / "a.md", "# A\n")
    reach = Reach(ignore=ignore_of(["kept/"], caseless=False))
    for folder in (".git", "node_modules", "kept"):
        assert scan_one(tmp_path / "notes", f"{folder}/a.md", reach).found.files == {}
    assert scan_one(tmp_path / "notes", "kept/a.md", reach).found.left_out == 1


def test_a_file_of_no_kind_sift_reads_or_gone_is_not_found(tmp_path: Path) -> None:
    write(tmp_path / "notes" / "a.exe", "MZ")
    for named in ("a.exe", "gone.md"):
        scanned = scan_one(tmp_path / "notes", named)
        assert (scanned.found.files, scanned.refusals) == ({}, {})


def test_a_file_named_through_a_step_up_or_in_place_leads_outside_on_every_system(tmp_path: Path) -> None:
    write(tmp_path / "other" / "a.md", "# A\n")
    write(tmp_path / "notes" / "b.md", "# B\n")
    for platform in ("linux", "win32"):
        for named in ("../other/a.md", "./b.md"):
            scanned = scan_one(tmp_path / "notes", named, Reach(platform=platform))
            assert (scanned.found.files, scanned.why[named]) == ({}, WhyLeftOut.OUTSIDE)


def test_a_file_named_by_an_anchored_path_or_by_steps_up_its_platform_separates_leads_outside(tmp_path: Path) -> None:
    other = write(tmp_path / "other" / "a.md", "# A\n")
    write(tmp_path / "notes" / "sub" / "b.md", "# B\n")
    named = {
        "win32": (
            "..\\other\\a.md",
            "sub\\..\\..\\other\\a.md",
            "sub/..\\..\\other\\a.md",
            "C:a.md",
            "\\a.md",
            other.as_posix(),
            f"//?/{other.as_posix()}",
        ),
        "linux": (f"/{other.as_posix()}", "/a.md", "//a.md"),
    }
    for platform, written in named.items():
        for each in written:
            scanned = scan_one(tmp_path / "notes", each, Reach(platform=platform))
            assert (scanned.found.files, scanned.why[each]) == ({}, WhyLeftOut.OUTSIDE)


def test_a_file_named_as_windows_reads_another_name_is_left_out_unlooked_on_windows_alone(
    tmp_path: Path,
) -> None:
    nowhere = tmp_path / "nowhere"
    for named in ("a.md.", "a.md ", "a.md::$DATA", "sub/a.md:s.md"):
        on_windows, elsewhere = (scan_one(nowhere, named, Reach(platform=each)) for each in ("win32", "linux"))
        assert (on_windows.found.files, on_windows.why[named]) == ({}, WhyLeftOut.ANOTHER_NAME)
        assert WhyLeftOut.ANOTHER_NAME not in elsewhere.why.values()
