use xtask::comments;

use crate::source;

fn lines_flagged(path: &str, code: &[&str]) -> Vec<String> {
    comments::faults(&[source(path, &code.join("\n"))])
}

fn named(path: &str, lines: &[usize]) -> Vec<String> {
    lines.iter().map(|line| format!("{path}:{line}: {}", comments::SAID)).collect()
}

#[test]
fn a_comment_of_any_kind_is_named() {
    let code = [
        "/// what a function does",
        "fn first() {",
        "    let address = 1; // why",
        "    let block = 2; /* a block */ let after = 3;",
        "    let multi = 4; /* a block",
        "    in the middle",
        "    that goes on */ let after = 5;",
        "    let clear = 6;",
        "}",
        "//! inner",
    ];
    let path = "crates/one/src/a.rs";
    assert_eq!(lines_flagged(path, &code), named(path, &[1, 3, 4, 5, 6, 7, 10]));
}

#[test]
fn text_that_looks_like_a_comment_is_not_one() {
    let code = [
        "fn first() {",
        "    let address = \"https://example.org/a\";",
        "    let quote = '\"'; let mark = '\\''; let slash = '/'; let life: &'static str = \"//\";",
        "    let escaped = \"a \\\" // still text\";",
        "    let newline = '\\n'; let unicode = '\\u{1F600}'; let open = '\\",
        "    let raw = r#\"one \" // two",
        "    // still inside the raw text\"#;",
        "    let hashes = r##\"a \"# // b\"##;",
        "    let bytes = br\"// bytes\"; let name = bar; let ident = r#type;",
        "    let long = \"first",
        "    // second line of the same text",
        "    end\";",
        "    let plain = r\"//\";",
        "}",
    ];
    let path = "crates/one/src/a.rs";
    assert_eq!(lines_flagged(path, &code), Vec::<String>::new());
}

#[test]
fn a_comment_after_text_or_a_literal_is_named() {
    let code = [
        "let a = \"text\"; // one",
        "let b = '\\''; // two",
        "let c = r#\"raw\"#; // three",
        "let d = 'x'; /* four */",
        "let e = a_str_r; // five",
        "let f = *ptr / 2;",
        "let g = ra\"x\"; // six",
    ];
    let path = "xtask/src/a.rs";
    assert_eq!(lines_flagged(path, &code), named(path, &[1, 2, 3, 4, 5, 7]));
}

#[test]
fn every_source_is_scanned_on_its_own_and_empty_ones_are_clean() {
    let sources = [
        source("crates/one/src/a.rs", "/* open"),
        source("crates/one/src/b.rs", "let x = 1;\n\n"),
        source("crates/one/src/c.rs", ""),
        source("crates/one/src/d.rs", "// last"),
    ];
    let mut expected = named("crates/one/src/a.rs", &[1]);
    expected.extend(named("crates/one/src/d.rs", &[1]));
    assert_eq!(comments::faults(&sources), expected);
}

#[test]
fn a_block_comment_ends_only_at_its_closing_mark_and_a_quote_inside_a_literal_opens_nothing() {
    let path = "crates/one/src/a.rs";
    let code = [
        "fn f() {",
        "    let star = 1; /* a block",
        "     * whose lines start with a star",
        "     */ let after = 2;",
        "    let quote = '\\\"'// why",
        "    let raw = cr\"\\\"; // why",
        "    let bytes = br\"\\\"; // why",
        "    let fine = 3;",
        "}",
    ];
    assert_eq!(lines_flagged(path, &code), named(path, &[2, 3, 4, 5, 6, 7]));
}
