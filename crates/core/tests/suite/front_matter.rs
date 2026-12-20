use sift_core::fields::{MARK, date_like, front, keep, number_like, prefix, term, value};

fn pairs(list: &[(&str, &str)]) -> Vec<sift_core::fields::FieldValue> {
    let named = |(key, held): &(&str, &str)| sift_core::fields::FieldValue {
        name: (*key).to_owned(),
        value: (*held).to_owned(),
    };
    list.iter().map(named).collect()
}

#[test]
fn a_block_of_key_value_lines_gives_one_pair_each() {
    let text = "---\ntitle: Hello World\nyear: 2024\n---\nbody: not a field\n";
    assert_eq!(front(text), pairs(&[("title", "Hello World"), ("year", "2024")]));
}

#[test]
fn text_without_an_opening_line_has_no_fields() {
    for text in ["", "title: x\n---\n", "\n---\ntitle: x\n---\n", "--\ntitle: x\n---\n", "----\ntitle: x\n---\n"] {
        assert_eq!(front(text), Vec::new(), "{text:?}");
    }
}

#[test]
fn a_leading_byte_order_mark_and_trailing_blanks_on_the_fence_are_allowed() {
    assert_eq!(front("\u{feff}---\nkind: note\n---\n"), pairs(&[("kind", "note")]));
    assert_eq!(front("---  \t\nkind: note\n---\n"), pairs(&[("kind", "note")]));
    assert_eq!(front("---\r\nkind: note\r\n---\r\n"), pairs(&[("kind", "note")]));
}

#[test]
fn the_block_ends_at_three_dashes_or_three_dots() {
    assert_eq!(front("---\na: 1\n...\nb: 2\n"), pairs(&[("a", "1")]));
    assert_eq!(front("---\na: 1\n---  \nb: 2\n---\n"), pairs(&[("a", "1")]));
}

#[test]
fn an_unclosed_block_gives_no_fields() {
    assert_eq!(front("---\na: 1\nb: 2"), Vec::new());
}

#[test]
fn a_bracketed_list_gives_one_pair_per_item_with_quotes_removed() {
    let text = "---\ntags: [alpha, \"beta gamma\", 'delta']\n---\n";
    assert_eq!(front(text), pairs(&[("tags", "alpha"), ("tags", "beta gamma"), ("tags", "delta")]));
}

#[test]
fn a_key_followed_by_dash_lines_gives_one_pair_per_item() {
    let text = "---\ntags:\n  - one\n  - \"two words\"\n  - 'three'\nyear: 1999\n---\n";
    let expected = pairs(&[("tags", "one"), ("tags", "two words"), ("tags", "three"), ("year", "1999")]);
    assert_eq!(front(text), expected);
}

#[test]
fn a_dash_line_after_a_plain_line_is_not_an_item() {
    assert_eq!(front("---\ntitle: x\n- stray\n---\n"), pairs(&[("title", "x")]));
    assert_eq!(front("---\ntags:\n- a\nother: y\n- b\n---\n"), pairs(&[("tags", "a"), ("other", "y")]));
}

#[test]
fn quotes_are_removed_only_when_they_match_and_wrap_the_value() {
    let text = "---\na: \"x y\"\nb: 'z'\nc: \"open\nd: it's\ne: \"mixed'\n---\n";
    let expected = pairs(&[("a", "x y"), ("b", "z"), ("c", "\"open"), ("d", "it's"), ("e", "\"mixed'")]);
    assert_eq!(front(text), expected);
}

#[test]
fn only_the_first_colon_splits_a_line() {
    let text = "---\nlink: http://example.com:80/a\n---\n";
    assert_eq!(front(text), pairs(&[("link", "http://example.com:80/a")]));
}

#[test]
fn indented_keys_comments_and_lines_without_a_colon_are_skipped() {
    let text = "---\n  nested: 1\n\tother: 2\n# note: 3\njust words\nkept: 4\n---\n";
    assert_eq!(front(text), pairs(&[("kept", "4")]));
}

#[test]
fn empty_keys_values_and_items_give_no_pair() {
    let text = "---\n: nothing\nempty:\nblank: \"\"\nlist: [a, , b]\n---\n";
    assert_eq!(front(text), pairs(&[("list", "a"), ("list", "b")]));
}

#[test]
fn values_over_200_bytes_are_dropped_and_200_are_kept() {
    let long = "x".repeat(201);
    let fits = "y".repeat(200);
    let text = format!("---\nlong: {long}\nfits: {fits}\n---\n");
    assert_eq!(front(&text), pairs(&[("fits", fits.as_str())]));
    let wide = "é".repeat(101);
    assert_eq!(front(&format!("---\nwide: {wide}\n---\n")), Vec::new());
}

#[test]
fn at_most_64_fields_are_kept_and_a_dropped_value_takes_no_place() {
    let lines: String = (0..70).map(|number| ["k", &number.to_string(), ": v\n"].concat()).collect();
    let text = format!("---\nlong: {}\n{lines}---\n", "z".repeat(300));
    let fields = front(&text);
    assert_eq!(fields.len(), 64);
    assert_eq!(fields.first(), pairs(&[("k0", "v")]).first());
    assert_eq!(fields.last(), pairs(&[("k63", "v")]).first());
}

#[test]
fn keep_applies_the_same_limits_to_pairs_from_other_sources() {
    let mut fields = Vec::new();
    for (key, value) in [("a", "1"), ("", "x"), ("b", ""), ("c", &"q".repeat(201)), ("d", "4"), ("e", "'5'")] {
        keep(&mut fields, key, value);
    }
    assert_eq!(fields, pairs(&[("a", "1"), ("d", "4"), ("e", "5")]));
    let mut many = Vec::new();
    (0..100).for_each(|number| keep(&mut many, &format!("k{number}"), "v"));
    assert_eq!((many.len(), many.last()), (64, pairs(&[("k63", "v")]).first()));
}

#[test]
fn a_list_of_millions_of_items_keeps_the_first_that_fit() {
    let text = format!("---\ntags: [{}]\n---\n", "x,".repeat(2_000_000));
    let fields = front(&text);
    assert_eq!(fields.len(), 64);
}

#[test]
fn a_term_holds_the_mark_the_folded_key_and_the_folded_value() {
    assert_eq!(term("Year", " 2024 "), format!("{MARK}year=2024"));
    assert_eq!(term(" Café ", "Crème"), format!("{MARK}cafe=creme"));
    assert_eq!(prefix(" Tags "), format!("{MARK}tags="));
}

#[test]
fn a_term_starts_with_its_fields_prefix_and_no_other() {
    let held = term("tag", "red");
    assert_eq!(value(&held, &prefix("tag")), Some("red"));
    assert_eq!(value(&held, &prefix("tags")), None);
    assert_eq!(value(&held, &prefix("ta")), None);
    assert_eq!(value("red", &prefix("tag")), None);
}

#[test]
fn a_term_is_never_a_word() {
    let words = sift_core::words::terms("tag red tag=red year 2024");
    assert!(words.iter().all(|word| !word.contains(MARK)));
}

#[test]
fn a_key_that_holds_the_mark_between_key_and_value_is_left_out() {
    assert_eq!(front("---\na=b: c\nkind: note\n---\n"), pairs(&[("kind", "note")]));
    let mut fields = Vec::new();
    keep(&mut fields, "a=b", "c");
    keep(&mut fields, "a", "b=c");
    assert_eq!(fields, pairs(&[("a", "b=c")]));
    assert_ne!(term("a", "b=c"), term("ab", "c"));
}

#[test]
fn numbers_and_dates_are_recognised_by_their_marks_and_length() {
    assert!(number_like("1e3"));
    assert!(number_like("-2.5"));
    assert!(number_like("+4"));
    assert!(!number_like("nan"));
    assert!(!number_like("1E3"));
    assert!(!number_like(""));
    assert!(date_like("2024-05"));
    assert!(date_like("2024-05-17t10:30"));
    assert!(!date_like("2024-1"));
    assert!(!date_like("2024-05-17z"));
}
