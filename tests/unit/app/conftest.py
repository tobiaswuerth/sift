from pathlib import Path

import pytest

from sift.api.collections import (
    AddCollection,
)
from sift.api.embedding import EmbedCollections
from sift.api.sharing import (
    ShareCollections,
)
from sift.app.collections import add
from sift.app.embedding import embed
from sift.app.sharing import share
from sift.settings import Settings
from tests.files import write
from tests.homes import indexed, quiet
from tests.models import Hashed
from tests.scans import scan


@pytest.fixture
def scans(tmp_path: Path, home: Path) -> Path:
    root = tmp_path / "scans"
    write(root / "note.md", "# Note\n\nwords\n")
    (root / "scan.pdf").write_bytes(scan(pages=2))
    add(home, AddCollection(str(root)))
    return root


@pytest.fixture
def there(tmp_path: Path) -> Settings:
    home = tmp_path / "there"
    for name, agents in (("notes", True), ("diary", True), ("secret", False)):
        write(
            tmp_path / "far" / name / "robots.md",
            f"---\nyear: 2024\n---\n# Robots in {name}\n\nThe robot vacuum broke.\n",
        )
        add(home, AddCollection(str(tmp_path / "far" / name), agents=agents))
    indexed(home)
    share(home, ShareCollections(("notes", "secret")))
    (tmp_path / "user").mkdir()
    return Settings(home=home, user=tmp_path / "user", cwd=tmp_path, state=tmp_path / "state")


@pytest.fixture
def here(tmp_path: Path) -> Path:
    home = tmp_path / "here"
    write(tmp_path / "near" / "mine" / "robot.md", "# My robot\n\nMy robot vacuum broke too.\n")
    add(home, AddCollection(str(tmp_path / "near" / "mine")))
    indexed(home)
    embed(home, EmbedCollections(), quiet, Hashed())
    return home
