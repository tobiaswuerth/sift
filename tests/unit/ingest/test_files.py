import io
import os
import shutil
import subprocess
import sys
import tracemalloc
from collections.abc import Callable
from pathlib import Path
from typing import override

import pytest

from sift.ingest.files import (
    CHANGED,
    PIECE_BYTES,
    ChangedError,
    Listings,
    at_most,
    identity_at,
    pieces_of,
    read_in_pieces,
)
from tests.files import write


def test_a_file_is_read_only_while_it_is_the_one_scanned(tmp_path: Path) -> None:
    path, other = write(tmp_path / "a.md", "first"), write(tmp_path / "b.md", "second")
    scanned = identity_at(path)
    assert (at_most(path, 10, scanned), at_most(path, 10, None)) == (b"first", b"first")
    other.replace(path)
    with pytest.raises(ChangedError, match="read again at the next index"):
        at_most(path, 10, scanned)
    assert at_most(path, 3, None) == b"seco"


def read_at_most(path: Path) -> bytes:
    return at_most(path, 64 << 20, None)


def read_streamed(path: Path) -> bytes:
    with pieces_of(path, None) as pieces:
        return b"".join(pieces)


@pytest.mark.parametrize("read", [read_at_most, read_streamed])
def test_a_small_file_is_read_without_a_buffer_as_large_as_its_piece(
    tmp_path: Path, read: Callable[[Path], bytes]
) -> None:
    path = write(tmp_path / "a.md", "small")
    tracemalloc.start()
    try:
        assert read(path) == b"small"
        _, peak = tracemalloc.get_traced_memory()
    finally:
        tracemalloc.stop()
    assert peak < PIECE_BYTES * 3 // 2


class Asked(io.BytesIO):
    def __init__(self, held: bytes) -> None:
        super().__init__(held)
        self.asked: list[int | None] = []

    @override
    def read(self, size: int | None = -1, /) -> bytes:
        self.asked.append(size)
        return super().read(size)


def test_a_small_note_is_read_in_two_reads_of_64_kib_its_text_and_its_end() -> None:
    raw = Asked(b"# Note\n\n" + b"words " * 230)
    assert b"".join(read_in_pieces(raw)) == raw.getvalue()
    assert raw.asked == [64 << 10, 64 << 10]


def test_a_note_longer_than_a_piece_is_streamed_in_whole_pieces_and_its_rest(tmp_path: Path) -> None:
    path = tmp_path / "long.md"
    path.write_bytes(b"words " * ((2 * PIECE_BYTES + 7) // 6) + b"end")
    with pieces_of(path, identity_at(path)) as parts:
        read = list(parts)
    assert b"".join(read) == path.read_bytes()
    assert [len(piece) for piece in read] == [PIECE_BYTES, PIECE_BYTES, path.stat().st_size - 2 * PIECE_BYTES]


def test_a_file_longer_than_one_read_is_read_whole_or_cut_one_byte_past_the_limit(tmp_path: Path) -> None:
    path = tmp_path / "long.md"
    path.write_bytes(bytes(range(256)) * (5 * PIECE_BYTES // 512))
    whole = path.read_bytes()
    assert at_most(path, 4 * PIECE_BYTES, None) == whole
    assert at_most(path, PIECE_BYTES + 7, None) == whole[: PIECE_BYTES + 8]


@pytest.mark.skipif(sys.platform == "win32", reason="named pipes on Windows live apart from files")
def test_a_pipe_where_a_file_was_scanned_is_named_changed_not_waited_for(tmp_path: Path) -> None:
    command = shutil.which("mkfifo")
    assert command is not None
    _ = subprocess.run([command, str(tmp_path / "note.md")], check=True)
    with pytest.raises(ChangedError, match=CHANGED):
        at_most(tmp_path / "note.md", 100, None)


def test_a_folder_where_a_file_was_scanned_is_named_changed(tmp_path: Path) -> None:
    (tmp_path / "note.md").mkdir()
    with pytest.raises(OSError, match=CHANGED if sys.platform != "win32" else "denied"):
        at_most(tmp_path / "note.md", 100, None)


def test_a_name_the_folder_lists_otherwise_is_given_as_listed_and_one_gone_is_passed_over(tmp_path: Path) -> None:
    write(tmp_path / "notes" / "named.md")
    os.link(tmp_path / "notes" / "named.md", tmp_path / "notes" / "Listed.md")
    listings = Listings({tmp_path / "notes": (frozenset({"gone.md", "Listed.md"}), ("gone.md", "Listed.md"))})
    assert listings.listed_as(tmp_path, "notes/named.md") == "notes/Listed.md"
    assert listings.listed_as(tmp_path, "notes/never.md") == "notes/never.md"
    assert listings.listed_as(tmp_path, "notes/a\N{NULL}.md") == "notes/a\N{NULL}.md"
