from pathlib import Path

import pytest

from sift.api.collections import AddCollection
from sift.app.collections import add
from tests.files import write
from tests.scans import scan


@pytest.fixture
def scans(tmp_path: Path, home: Path) -> Path:
    root = tmp_path / "scans"
    write(root / "note.md", "# Note\n\nwords\n")
    (root / "scan.pdf").write_bytes(scan(pages=2))
    add(home, AddCollection(str(root)))
    return root
