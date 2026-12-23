use sift_core::fields::{DateParts, FieldValue, HeldFields, MARK, date_like, dated, term};
use sift_core::front_matter::{Unreadable, read};

fn values(text: &str) -> Result<Vec<FieldValue>, Unreadable> {
    read(text).map(|front| front.fields.into_values())
}

fn front(text: &str) -> Vec<FieldValue> {
    values(text).unwrap_or_default()
}

pub(crate) fn pairs(list: &[(&str, &str)]) -> Vec<FieldValue> {
    let named = |(key, held): &(&str, &str)| FieldValue { name: (*key).to_owned(), value: (*held).to_owned() };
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
fn quotes_are_removed_only_when_they_match_and_wrap_the_value() {
    let text = "---\na: \"x y\"\nb: 'z'\nd: it's\ne: 'it''s'\n---\n";
    let expected = pairs(&[("a", "x y"), ("b", "z"), ("d", "it's"), ("e", "it's")]);
    assert_eq!(front(text), expected);
}

#[test]
fn quotes_that_are_part_of_a_yaml_value_stay_in_it() {
    let text = "---\na: \"\\\"x\\\"\"\nb: \"'y:'\"\n---\n";
    assert_eq!(front(text), pairs(&[("a", "\"x\""), ("b", "'y:'")]));
}

#[test]
fn an_unclosed_quote_makes_the_front_matter_unreadable() {
    for text in ["---\nc: \"open\n---\n", "---\ne: \"mixed'\n---\n"] {
        assert_eq!(front(text), Vec::new(), "{text:?}");
        assert!(matches!(read(text), Err(Unreadable::Syntax(_))), "{text:?}");
    }
}

#[test]
fn a_stray_dash_or_plain_words_after_a_mapping_make_the_front_matter_unreadable() {
    for text in ["---\ntitle: x\n- stray\n---\n", "---\ntitle: x\njust words\n---\n"] {
        assert_eq!(front(text), Vec::new(), "{text:?}");
        assert!(matches!(read(text), Err(Unreadable::Syntax(_))), "{text:?}");
    }
}

#[test]
fn only_the_first_colon_splits_a_line() {
    let text = "---\nlink: http://example.com:80/a\n---\n";
    assert_eq!(front(text), pairs(&[("link", "http://example.com:80/a")]));
}

#[test]
fn comments_and_nested_keys_become_dotted_names() {
    let text = "---\n# note: 3\nparent:\n  child: 1\nkept: 4\n---\n";
    assert_eq!(front(text), pairs(&[("parent.child", "1"), ("kept", "4")]));
}

#[test]
fn empty_keys_values_and_items_give_no_pair() {
    let text = "---\n: nothing\nempty:\nblank: \"\"\nlist: [a, b]\n---\n";
    assert_eq!(front(text), pairs(&[("list", "a"), ("list", "b")]));
}

#[test]
fn nested_mappings_and_lists_become_dotted_fields_and_repeated_values() {
    let text = concat!(
        "---\n",
        "author:\n  name: Ada\n  address:\n    city: Oslo\n",
        "tags: [a, b]\n",
        "nested: [[c, d], e]\n",
        "items:\n  - sku: x\n    qty: 2\n  - sku: y\n    qty: 3\n",
        "---\n"
    );
    let expected = pairs(&[
        ("author.name", "Ada"),
        ("author.address.city", "Oslo"),
        ("tags", "a"),
        ("tags", "b"),
        ("nested", "c"),
        ("nested", "d"),
        ("nested", "e"),
        ("items.sku", "x"),
        ("items.qty", "2"),
        ("items.sku", "y"),
        ("items.qty", "3"),
    ]);
    assert_eq!(front(text), expected);
}

#[test]
fn duplicate_keys_keep_every_value_in_order() {
    let text = "---\na: 1\na: 2\ntags: [x]\ntags:\n  - y\n---\n";
    assert_eq!(front(text), pairs(&[("a", "1"), ("a", "2"), ("tags", "x"), ("tags", "y")]));
}

#[test]
fn anchors_and_aliases_expand_within_their_budget() {
    let text = concat!(
        "---\n",
        "one: &one hello\n",
        "again: *one\n",
        "list: &list [a, \"b c\"]\n",
        "copy: *list\n",
        "base: &base {name: Ada, address: {city: Oslo}}\n",
        "use: *base\n",
        "---\n"
    );
    let expected = pairs(&[
        ("one", "hello"),
        ("again", "hello"),
        ("list", "a"),
        ("list", "b c"),
        ("copy", "a"),
        ("copy", "b c"),
        ("base.name", "Ada"),
        ("base.address.city", "Oslo"),
        ("use.name", "Ada"),
        ("use.address.city", "Oslo"),
    ]);
    assert_eq!(front(text), expected);
}

#[test]
fn an_alias_bomb_is_refused_within_the_budget() {
    let text = concat!(
        "---\n",
        "a: &a [\"\", \"\", \"\", \"\", \"\", \"\", \"\", \"\", \"\", \"\"]\n",
        "b: &b [*a, *a, *a, *a, *a, *a, *a, *a, *a, *a]\n",
        "c: &c [*b, *b, *b, *b, *b, *b, *b, *b, *b, *b]\n",
        "d: &d [*c, *c, *c, *c, *c, *c, *c, *c, *c, *c]\n",
        "e: *d\n",
        "---\n"
    );
    assert_eq!(front(text), Vec::new());
    assert_eq!(values(text), Err(Unreadable::Anchors));
}

#[test]
fn what_stands_under_an_empty_key_or_inside_a_key_gives_no_fields() {
    let text = concat!(
        "---\n",
        "\"\":\n  inner: lost\n  deeper:\n    - also lost\n",
        "? {complex: key}\n: under a key that is no text\n",
        "? [a, b]\n: {nested: lost too}\n",
        "kept: yes\n",
        "---\n"
    );
    assert_eq!(values(text), Ok(pairs(&[("kept", "yes")])));
}

#[test]
fn text_without_anchors_spends_none_of_the_budget_for_them() {
    let empties = vec!["\"\""; 5_000].join(", ");
    let text = format!("---\nmany: [{empties}]\nnested:\n  more: [{empties}]\nkept: yes\n---\n");
    assert_eq!(values(&text), Ok(pairs(&[("kept", "yes")])));
}

#[test]
fn anchored_nodes_are_read_up_to_exactly_the_budget() {
    let anchored = |count: usize| {
        let empties = vec!["\"\""; count].join(", ");
        format!("---\nheld: &held [{empties}]\nkept: yes\n---\n")
    };
    assert_eq!(values(&anchored(4_095)), Ok(pairs(&[("kept", "yes")])));
    assert_eq!(values(&anchored(4_096)), Err(Unreadable::Anchors));
}

#[test]
fn a_self_referencing_anchor_is_refused() {
    let text = "---\na: &x {b: *x}\n---\n";
    assert_eq!(front(text), Vec::new());
    assert_eq!(values(text), Err(Unreadable::Anchors));
}

#[test]
fn tabs_inside_scalars_are_kept_but_a_tab_that_indents_a_key_is_unreadable() {
    assert_eq!(front("---\ntitle: a\tb\n---\n"), pairs(&[("title", "a\tb")]));
    let bad = "---\na: 1\n\tb: 2\n---\n";
    assert_eq!(front(bad), Vec::new());
    assert!(matches!(read(bad), Err(Unreadable::Syntax(_))));
}

#[test]
fn megabytes_of_front_matter_keep_the_limits() {
    let long = "x".repeat(2 << 20);
    let text = format!("---\nlong: {long}\nkept: yes\n---\n");
    assert_eq!(front(&text), pairs(&[("kept", "yes")]));
    let items = format!("---\nlist: [{}]\n---\n", "a,".repeat(1 << 18));
    assert_eq!(front(&items), pairs(&[("list", "a"); 64]));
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
fn pairs_from_other_sources_are_held_as_given_within_the_same_limits() {
    let mut fields = HeldFields::default();
    for (key, value) in [("a", "1"), ("", "x"), ("b", " "), ("c", &"q".repeat(201)), (" d ", "4"), ("e", "'5'")] {
        fields.hold(key, value);
    }
    fields.hold("motto", "\"Alpha\" or \"Beta\"");
    assert_eq!((fields.dropped(), fields.first_dropped()), (3, Some("")));
    let expected = pairs(&[("a", "1"), ("d", "4"), ("e", "'5'"), ("motto", "\"Alpha\" or \"Beta\"")]);
    assert_eq!(fields.into_values(), expected);
    let mut many = HeldFields::default();
    (0..100).for_each(|number| many.hold(&format!("k{number}"), "v"));
    assert_eq!((many.dropped(), many.first_dropped()), (36, Some("k64")));
    assert_eq!((many.values().len(), many.values().last()), (64, pairs(&[("k63", "v")]).first()));
}

#[test]
fn a_name_left_out_is_told_by_its_first_200_bytes() {
    let mut fields = HeldFields::default();
    fields.leave_out(&"é".repeat(101));
    fields.leave_out("later");
    assert_eq!((fields.dropped(), fields.first_dropped()), (2, Some("é".repeat(100).as_str())));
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
}

#[test]
fn a_term_is_never_a_word() {
    let words = sift_core::words::terms("tag red tag=red year 2024");
    assert!(words.iter().all(|word| !word.contains(MARK)));
}

#[test]
fn a_key_that_holds_the_mark_between_key_and_value_is_left_out() {
    assert_eq!(front("---\na=b: c\nkind: note\n---\n"), pairs(&[("kind", "note")]));
    let mut fields = HeldFields::default();
    fields.hold("a=b", "c");
    fields.hold("a", "b=c");
    assert_eq!(fields.into_values(), pairs(&[("a", "b=c")]));
    assert_ne!(term("a", "b=c"), term("ab", "c"));
}

#[test]
fn dates_are_recognised_by_their_marks_and_length() {
    assert!(date_like("2024-05"));
    assert!(date_like("2024-05-17t10:30"));
    assert!(!date_like("2024-1"));
    assert!(!date_like("2024-05-17z"));
}

#[test]
fn a_time_alone_and_a_day_without_its_time_are_no_dates() {
    for text in ["08:30:00", "2024-05-17t", "t10:30:00", "-2024-05"] {
        assert!(!date_like(text), "{text}");
    }
    assert!(date_like("2024-05-17t10"));
}

#[test]
fn a_moment_with_a_zone_or_a_fraction_is_a_date_by_its_written_parts() {
    let written = Some(DateParts { day: "2024-05-17", time: "10:30:00" });
    for end in ["z", "+02:00", "-0500", "+02", ".5", ".123z", ".123456-05:00"] {
        assert_eq!(dated(&format!("2024-05-17t10:30:00{end}")), written, "{end}");
    }
    for end in ["z", "zz", "+", "+2:0:0", "+0a", ".", ".z", ".5.5", "+01+02", "z+01"] {
        assert_eq!(dated(&format!("2024-05-17t{end}")), None, "{end}");
    }
    for end in ["zz", "+", "+2:0:0", "+0a", ".", ".z", ".5.5", "+01+02", "z+01"] {
        assert_eq!(dated(&format!("2024-05-17t10:30:00{end}")), None, "{end}");
    }
}

#[test]
fn an_unreadable_front_matter_tells_its_cause() {
    assert_eq!(Unreadable::Syntax("bad".to_owned()).to_string(), "its front matter is not YAML: bad");
    assert_eq!(Unreadable::Anchors.to_string(), "its front matter expands anchors beyond the limit");
}

#[test]
fn complex_and_anchored_keys_follow_yaml_structure() {
    let text = "---
&anchor key: 1
? [a, b]
: 2
? *anchor
: 3
copy: &base {x: 1}
again: *base
---
";
    assert_eq!(front(text), pairs(&[("key", "1"), ("key", "3"), ("copy.x", "1"), ("again.x", "1")]));
}

#[test]
fn a_root_anchored_mapping_and_an_aliased_field_list_expand_within_limits() {
    assert_eq!(
        front(
            "---
&root {a: 1}
---
"
        ),
        pairs(&[("a", "1")])
    );
    let many = (0..70).map(|number| number.to_string()).collect::<Vec<_>>().join(", ");
    let text = format!("---\nbad=key: &list [{many}]\ncopy: *list\n---\n");
    assert_eq!(front(&text).len(), 64);
}

#[test]
fn empty_keys_with_collections_and_aliases_add_no_fields() {
    let text = "---\nbase: &b [a, b]\n? *b\n: c\n\"\": [d, e]\nother: &o x\n\"\": *o\n---\n";
    assert_eq!(front(text), pairs(&[("base", "a"), ("base", "b"), ("other", "x")]));
}
