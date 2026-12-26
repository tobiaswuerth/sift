use xtask::encoding;
use xtask::texts::readings;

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
