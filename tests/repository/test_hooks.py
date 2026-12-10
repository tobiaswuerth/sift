from pathlib import Path

CONFIG = Path(__file__).parents[2] / ".pre-commit-config.yaml"
MERGES_TOO = "default_install_hook_types: [pre-commit, pre-merge-commit]"


def test_the_hooks_check_merge_commits_too() -> None:
    lines = CONFIG.read_text(encoding="utf-8").splitlines()
    assert MERGES_TOO in lines, "a merge without conflicts runs no pre-commit hook: install pre-merge-commit too"
    assert not [line for line in lines if line.strip().startswith("stages:")], "a hook held to some stages skips merges"
