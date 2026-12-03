from pathlib import Path

from sift.settings import Settings
from tests.surface.commands import ran

PAGE = "<html><head>{meta}</head><body><h1>Überschrift</h1><p>Müller, Straße, café</p></body></html>"
TEXT = "# Überschrift\n\nMüller, Straße, café\n"


def test_index_reads_web_pages_saved_in_other_encodings_than_utf8(settings: Settings, notes: Path) -> None:
    (notes / "ansi.html").write_bytes(PAGE.format(meta='<meta charset="windows-1252">').encode("cp1252"))
    (notes / "unicode.htm").write_bytes(PAGE.format(meta="").encode("utf-16"))
    assert ran(settings, "add", str(notes))[0] == 0
    assert ran(settings, "index")[0] == 0
    assert ran(settings, "get", "notes/ansi.html") == (0, TEXT, "")
    assert ran(settings, "get", "notes/unicode.htm") == (0, TEXT, "")
