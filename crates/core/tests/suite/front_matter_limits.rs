use sift_core::fields::{FieldValue, HeldFields};
use sift_core::front_matter::{FrontMatter, Unreadable, read};

use crate::front_matter::pairs;

fn held(text: &str) -> Result<HeldFields, Unreadable> {
    read(text).map(|front| front.fields)
}

fn told(text: &str) -> Result<(Vec<FieldValue>, u64, Option<String>), Unreadable> {
    let fields = held(text)?;
    Ok((fields.values().to_vec(), fields.dropped(), fields.first_dropped().map(str::to_owned)))
}

fn nested(levels: usize) -> String {
    format!("---\nkept: yes\ndeep: {}x{}\n---\n", "[".repeat(levels), "]".repeat(levels))
}

#[test]
fn a_block_nested_64_levels_deep_is_read_and_one_more_is_refused() {
    assert_eq!(told(&nested(63)), Ok((pairs(&[("kept", "yes"), ("deep", "x")]), 0, None)));
    assert_eq!(held(&nested(64)), Err(Unreadable::Deep));
    let dashes = format!("---\ndeep:\n  {}x\n---\n", "- ".repeat(5_000));
    assert_eq!(held(&dashes), Err(Unreadable::Deep));
    let reason = held(&nested(200_000)).map_err(|refused| refused.to_string());
    assert!(reason.is_err_and(|reason| reason.contains("recursion limit exceeded")));
    assert_eq!(Unreadable::Deep.to_string(), "its front matter is nested more than 64 levels deep");
}

#[test]
fn a_name_past_200_bytes_is_left_out_with_all_that_stands_under_it() {
    let (fits, long) = ("n".repeat(200), "n".repeat(201));
    let beside = format!("---\n{fits}: a\n? {long}\n: b\nkept: yes\n---\n");
    let expected = pairs(&[(fits.as_str(), "a"), ("kept", "yes")]);
    assert_eq!(told(&beside), Ok((expected, 1, Some(fits.clone()))));
    let under = format!("---\n? {long}\n: inner: {{deeper: b}}\n  other: [c, d]\nkept: yes\n---\n");
    assert_eq!(told(&under), Ok((pairs(&[("kept", "yes")]), 1, Some(fits))));
}

#[test]
fn a_name_grown_past_200_bytes_by_its_parents_is_left_out() {
    let part = "p".repeat(99);
    let counts = |under: &str| {
        let text = format!("---\n{part}:\n  {under}:\n    a: fits\n    ab: too long\n---\n");
        held(&text).map(|fields| (fields.values().len(), fields.dropped()))
    };
    assert_eq!(counts(&part), Ok((0, 2)));
    assert_eq!(counts(&"p".repeat(98)), Ok((1, 1)));
}

#[test]
fn a_long_name_over_an_alias_is_left_out() {
    let long = "n".repeat(150);
    let text = format!("---\nbase: &b {{{long}: x}}\n{long}: *b\n---\n");
    let fields = held(&text).map(|fields| (fields.values().len(), fields.dropped()));
    assert_eq!(fields, Ok((1, 1)));
}

#[test]
fn a_null_gives_no_field_and_a_quoted_one_is_a_word() {
    let text = "---\ndue: null\na: ~\nb: Null\nc: NULL\nd:\ne: \"null\"\nf: nULL\ng: [null, x, ~]\n---\n";
    assert_eq!(told(text), Ok((pairs(&[("e", "null"), ("f", "nULL"), ("g", "x")]), 0, None)));
    let anchored = "---\nnone: &n null\nagain: *n\nword: !!str null\nnull: under\n---\n";
    assert_eq!(told(anchored), Ok((pairs(&[("word", "null"), ("null", "under")]), 0, None)));
}

#[test]
fn a_value_that_is_not_held_is_counted_and_the_first_named() {
    let long = "z".repeat(201);
    let text = format!("---\nblank: \"\"\nsummary: {long}\na=b: c\nkept: yes\n---\n");
    assert_eq!(told(&text), Ok((pairs(&[("kept", "yes")]), 2, Some("summary".to_owned()))));
    let lines: String = (0..70).map(|number| ["k", &number.to_string(), ": v\n"].concat()).collect();
    let fields = held(&format!("---\n{lines}---\n"));
    let counts = fields.map(|fields| (fields.values().len(), fields.dropped(), fields.first_dropped() == Some("k64")));
    assert_eq!(counts, Ok((64, 6, true)));
}

#[test]
fn a_collection_anchored_where_no_field_is_made_can_still_be_named() {
    let text = "---\n\"\": &a [x]\nb: *a\n? &k [y, z]\n: under\nc: *k\nkind: note\n---\n";
    let expected = pairs(&[("b", "x"), ("c", "y"), ("c", "z"), ("kind", "note")]);
    assert_eq!(told(text), Ok((expected, 0, None)));
}

#[test]
fn a_block_tells_how_many_lines_it_takes_and_none_where_it_is_no_mapping() {
    let lines = |text: &str| read(text).map(|front| front.lines);
    assert_eq!(lines("---\na: 1\nb: 2\n---\nText\n"), Ok(4));
    assert_eq!(lines("\u{feff}---\r\na: 1\r\n...\r\nText"), Ok(3));
    assert_eq!(lines("---\n\n---\nText"), Ok(0));
    assert_eq!(lines("---\nJust a line\n---\nText"), Ok(0));
    assert_eq!(lines("---\n- a\n- b: 1\n---\nText"), Ok(0));
    assert_eq!(read("no front matter"), Ok(FrontMatter::default()));
}

#[test]
fn an_anchor_over_too_many_values_is_told_as_that_and_not_as_an_expansion() {
    let anchored = format!("---\n&root\nlist: [{}]\n---\n", vec!["\"\""; 4_096].join(", "));
    let told = read(&anchored).map_err(|refused| refused.to_string());
    assert_eq!(told.err().as_deref(), Some("its front matter holds more than 4096 values under anchors"));
}

#[test]
fn a_fenced_block_that_is_no_mapping_drops_no_field() {
    let nothing = Ok((Vec::new(), 0, None));
    for body in ["Just a line", "- a\n- b", "- a: 1\n  b: [c, d]", "[a, {b: c}]", "&a text", "- &a x\n- *a"] {
        assert_eq!(told(&format!("---\n{body}\n---\nText\n")), nothing, "{body}");
    }
}

#[test]
fn a_name_is_held_without_the_marks_around_it_that_cannot_be_seen() {
    let text = "---\n\"\\u200b note \": a\n\"\\ufeff\": b\n---\n";
    assert_eq!(told(text), Ok((pairs(&[("note", "a")]), 1, Some(String::new()))));
}
