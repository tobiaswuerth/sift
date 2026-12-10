import re
import tomllib
from pathlib import Path
from typing import cast

ROOT = Path(__file__).parents[2]
PLATFORMS = {
    "ubuntu-latest": "sys_platform == 'linux' and platform_machine == 'x86_64'",
    "ubuntu-24.04-arm": "sys_platform == 'linux' and platform_machine == 'aarch64'",
    "macos-latest": "sys_platform == 'darwin' and platform_machine == 'arm64'",
    "windows-latest": "sys_platform == 'win32' and platform_machine == 'AMD64'",
}


def runners(workflow: str) -> set[str]:
    lists: list[str] = re.findall(r"\bos: \[([^\]]*)\]", workflow)
    included: list[str] = re.findall(r"\{os: ([\w.-]+),", workflow)
    return {*(name.strip() for names in lists for name in names.split(",")), *included}


def test_the_runners_of_a_workflow_are_read_from_its_lists_and_inclusions() -> None:
    workflow = "matrix:\n  os: [a-1, b.2]\n  include:\n    - {os: c, python: '3.12'}\n"
    assert runners(workflow) == {"a-1", "b.2", "c"}


def test_the_lock_requires_every_platform_ci_runs_on() -> None:
    project = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))
    uv = cast("dict[str, list[str]]", cast("dict[str, object]", project["tool"])["uv"])
    ci = runners((ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8"))
    assert ci - PLATFORMS.keys() == set(), "name the platform of each new runner in PLATFORMS"
    assert {PLATFORMS[runner] for runner in ci} - set(uv["required-environments"]) == set()


def test_every_dependency_says_why_its_lowest_version() -> None:
    project = (ROOT / "pyproject.toml").read_text(encoding="utf-8")
    listed = project.split("\ndependencies = [\n", 1)[1].split("\n]", 1)[0].split("\n")
    assert [line for line in listed if "# " not in line] == []


def test_the_coverage_badge_says_what_the_gate_enforces() -> None:
    project = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))
    report = cast("dict[str, dict[str, dict[str, int]]]", project["tool"])["coverage"]["report"]
    badge = f"https://img.shields.io/badge/coverage-{report['fail_under']}%25-brightgreen"
    assert badge in (ROOT / "README.md").read_text(encoding="utf-8")


def test_the_lock_holds_this_version_of_sift() -> None:
    project = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))
    lock = tomllib.loads((ROOT / "uv.lock").read_text(encoding="utf-8"))
    named = cast("dict[str, object]", project["project"])["name"]
    (own,) = [one for one in cast("list[dict[str, object]]", lock["package"]) if one["name"] == named]
    assert own["version"] == cast("dict[str, object]", project["project"])["version"], "run uv lock"


def test_every_gate_command_written_holds_to_the_lock_as_ci_does() -> None:
    written = [*ROOT.glob("*.md"), *(ROOT / "docs").glob("*.md"), *(ROOT / ".github").rglob("*.y*ml")]
    written.append(ROOT / ".github" / "pull_request_template.md")
    commands = [
        (path.name, found.group())
        for path in written
        for found in re.finditer(r"uv run(?: --[\w-]+)* --only-group gate nox", path.read_text(encoding="utf-8"))
    ]
    assert len(commands) > 1
    assert [(name, command) for name, command in commands if "--locked" not in command] == [], (
        "write uv run --locked: without it uv rewrites a stale uv.lock before the gate reads it"
    )
