import codecs
import cProfile
import itertools

import pytest
from hypothesis import assume, given
from hypothesis import strategies as st

from sift.domain.text.decoding import ansi, decoded, encodable, encoding_of, text_pieces

MARKS_OF_OTHER_ENCODINGS = (b"\xff\xfe", b"\xfe\xff", b"\x00\x00\xfe\xff")
BYTE_ORDER_MARK = "\N{ZERO WIDTH NO-BREAK SPACE}"


def ansi_as_sift_1(error: UnicodeError) -> tuple[str, int]:
    if not isinstance(error, UnicodeDecodeError):
        raise error
    return error.object[error.start : error.end].decode("cp1252", "replace"), error.end


codecs.register_error("tests.sift_1_ansi", ansi_as_sift_1)


def builtins_called(raw: bytes) -> set[str]:
    profile = cProfile.Profile()
    profile.runcall(decoded, raw)
    return {entry.code for entry in profile.getstats() if isinstance(entry.code, str)}


@given(st.binary(max_size=200))
def test_bytes_that_are_no_utf8_read_as_sift_1_read_them(raw: bytes) -> None:
    assume(not raw.startswith(MARKS_OF_OTHER_ENCODINGS))
    assert decoded(raw) == raw.decode("utf-8-sig", "tests.sift_1_ansi")


@given(st.text(max_size=100))
def test_utf8_reads_as_it_was_written_without_its_byte_order_mark(text: str) -> None:
    assert decoded(text.encode()) == text.removeprefix(BYTE_ORDER_MARK)


def test_a_byte_order_mark_says_the_encoding() -> None:
    assert decoded(f"{BYTE_ORDER_MARK}a".encode()) == "a"
    assert decoded(f"{BYTE_ORDER_MARK}a".encode("utf-16-le")) == "a"
    assert decoded(f"{BYTE_ORDER_MARK}a".encode("utf-16-be")) == "a"
    assert decoded(f"{BYTE_ORDER_MARK}a".encode("utf-32-le")) == "a"
    assert decoded(f"{BYTE_ORDER_MARK}a".encode("utf-32-be")) == "a"


def test_only_text_that_is_no_utf8_is_passed_through_character_by_character() -> None:
    assert not any("translate" in name for name in builtins_called("Zürich, 5 €".encode()))
    assert any("translate" in name for name in builtins_called("Zürich".encode("cp1252")))


def test_a_file_s_lines_end_in_newlines_alone() -> None:
    assert "".join(text_pieces([b"a\r", b"\nb\rc\n"])) == "a\nb\nc\n"
    assert list(text_pieces([])) == []


@pytest.mark.parametrize(
    "parts, text",
    [
        ([b"one\rtwo\rthree"], "one\ntwo\nthree"),
        ([b"one\rtwo\r"], "one\ntwo\n"),
        ([b"one\r\r\ntwo"], "one\n\ntwo"),
        ([b"one\r", b"\r\ntwo"], "one\n\ntwo"),
        ([b"one\r", b"two"], "one\ntwo"),
        ([b"one\r", b"\ntwo\r\n"], "one\ntwo\n"),
        ([b"one", b"\r"], "one\n"),
        ([b"\r"], "\n"),
        ([b"\r\r"], "\n\n"),
        ([b"a\r", b"\r", b"\nb"], "a\n\nb"),
    ],
)
def test_a_carriage_return_alone_ends_a_line_as_a_newline_does(parts: list[bytes], text: str) -> None:
    assert "".join(text_pieces(parts)) == text


@given(
    st.binary(max_size=40).map(lambda raw: raw.replace(b"x", b"\r\n").replace(b"y", b"\r")),
    st.sampled_from([b"", b"\xef\xbb\xbf", *MARKS_OF_OTHER_ENCODINGS]),
    st.lists(st.integers(0, 50), max_size=6),
)
def test_a_file_read_in_pieces_reads_as_it_reads_whole(raw: bytes, mark: bytes, cuts: list[int]) -> None:
    whole = mark + raw
    edges = [0, *sorted(min(cut, len(whole)) for cut in cuts), len(whole)]
    parts = [whole[start:end] for start, end in itertools.pairwise(edges)]
    assert "".join(text_pieces(parts)) == decoded(whole).replace("\r\n", "\n").replace("\r", "\n")


def test_the_encoding_of_a_file_read_line_by_line_is_told_by_its_first_bytes() -> None:
    assert encoding_of("{".encode("utf-32")) == ("utf-32", "replace")
    assert encoding_of("{".encode("utf-16")) == ("utf-16", "replace")
    assert encoding_of(b"{") == ("utf-8-sig", "surrogateescape")


@given(st.text(st.characters(codec=None), max_size=40))
def test_a_text_is_encodable_where_utf8_takes_it(text: str) -> None:
    assert encodable(text) == (text.encode(errors="replace").decode() == text)


def test_text_that_holds_no_byte_escaped_is_handed_back_as_it_is_and_an_escaped_byte_is_read_as_windows_reads_it() -> (
    None
):
    plain = "Z\u00fcrich \N{EURO SIGN}"
    assert ansi(plain) is plain
    assert ansi("a\udce9b\udc80") == "a\u00e9b\N{EURO SIGN}"
