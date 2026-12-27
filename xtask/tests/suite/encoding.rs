use xtask::encoding;
use xtask::texts::{nameless, readings, wide_marked};

use crate::source;

#[test]
fn a_source_that_begins_with_a_byte_order_mark_is_named() {
    let sources = [
        source("crates/one/src/marked.rs", "\u{feff}pub fn one() {}\n"),
        source("crates/one/src/plain.rs", "pub fn two() {}\n"),
        source("crates/one/src/inside.rs", "pub const MARK: char = '\u{feff}';\n"),
        source("crates/one/src/empty.rs", ""),
    ];
    assert_eq!(
        encoding::faults(&sources),
        ["crates/one/src/marked.rs begins with a byte-order mark: save it as UTF-8 without one"]
    );
}

#[test]
fn a_text_that_is_no_utf_8_is_read_in_every_way_it_may_be_meant_also_beside_a_nul() {
    assert_eq!(readings(b"plain"), ["plain"]);
    assert_eq!(readings(b"caf\xe9"), ["caf\u{fffd}", "caf\u{e9}"]);
    assert_eq!(readings(b"a\0b\0"), ["a\0b\0", "ab\0", "\u{6200}\0"]);
    let both = readings(b"\0caf\xe9 name");
    assert_eq!(both.len(), 4);
    assert_eq!(both.last().map(String::as_str), Some("\0caf\u{e9} name"));
}

#[test]
fn only_what_reads_as_text_behind_the_mark_of_wide_letters_is_such_a_text() {
    let little = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let big = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    let widest = |text: &str| -> Vec<u8> { text.chars().flat_map(|letter| u32::from(letter).to_le_bytes()).collect() };
    let widest_big =
        |text: &str| -> Vec<u8> { text.chars().flat_map(|letter| u32::from(letter).to_be_bytes()).collect() };
    let plain = "\u{feff}one\r\n\ttwo \u{e9} \u{1f600}";
    let paged = format!("{plain}\u{c}three\u{1}");
    let coloured = format!("{plain}\u{1b}[31mred\u{1b}[0m");
    let texts = [plain, &paged, &coloured, "\u{feff}"];
    for bytes in texts.iter().flat_map(|text| [little(text), big(text), widest(text), widest_big(text)]) {
        assert!(wide_marked(&bytes), "{bytes:?}");
        assert!(!wide_marked(&[&bytes[..], b"x"].concat()), "{bytes:?} and half a letter");
    }
    for bytes in [
        &b"\xff\xfe\x90\x00\x00\x00rest"[..],
        b"\xfe\xff\x00a\x00\x00",
        b"\xff\xfea\x00\x00\x00",
        b"\xff\xfea\x00\x00\xd8",
        b"\xfe\xff\xdc\x00\x00a",
        b"\xff\xfe\x00\x00\x00\x00\x11\x00",
        b"\xff\xfe\x00\x00a\x00\x00\x00\x00\x00\x00\x00",
        b"\x00\x00\xfe\xff\x00\x00\x00\x00",
        b"\x00\x00\xfe\xff\x00\x11\x00\x00",
        b"\xff",
        b"plain",
        b"",
    ] {
        assert!(!wide_marked(bytes), "{bytes:?}");
    }
    let unmarked = [little("one"), big("one")];
    assert_eq!(unmarked.iter().filter(|bytes| wide_marked(bytes)).count(), 0);
}

#[test]
fn who_signs_in_to_an_address_is_left_out_of_a_sentence() {
    for (said, kept) in [
        ("read Password for 'http://made-up@127.0.0.1:80': no", "read Password for 'http://127.0.0.1:80': no"),
        ("https://ada:made@up@example.org/one.git", "https://example.org/one.git"),
        ("at https://example.org/one by ada@example.org", "at https://example.org/one by ada@example.org"),
        ("one ssh://a@one.example two ssh://b@two.example", "one ssh://one.example two ssh://two.example"),
        ("nothing to leave out", "nothing to leave out"),
    ] {
        assert_eq!(nameless(said), kept);
    }
}
