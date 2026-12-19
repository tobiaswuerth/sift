use xtask::encoding;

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
