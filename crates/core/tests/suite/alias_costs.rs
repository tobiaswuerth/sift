use sift_core::front_matter::{Unreadable, read};

use crate::front_matter::pairs;

const HALF: usize = 512 << 10;

fn refusal(text: &str) -> Option<String> {
    read(text).err().map(|refused| refused.to_string())
}

fn expanding(opening: &str, pair: &str) -> String {
    format!("---\nk: &s {}\n{opening}{{{}}}\nkept: yes\n---\n", "w".repeat(HALF), vec![pair; 50_000].join(", "))
}

#[test]
fn aliases_that_would_copy_gigabytes_are_refused() {
    let limit = Some("its front matter expands anchors beyond the limit".to_owned());
    for text in [expanding("\"\": &m ", "*s : *s"), expanding("live: ", "*s : *s"), expanding("live: ", "*s : 1")] {
        assert!(text.len() < 2 << 20);
        assert_eq!(refusal(&text), limit);
    }
}

#[test]
fn a_key_named_by_an_alias_is_left_out_past_200_bytes() {
    let named = |length: usize| {
        let key = "n".repeat(length);
        read(&format!("---\nk: &s {key}\n? *s\n: a\n---\n")).map(|front| (front.fields.values().len(), key))
    };
    assert_eq!(named(200).map(|(held, _)| held), Ok(2));
    assert_eq!(named(201).map(|(held, _)| held), Ok(0));
    let shown = read(&format!("---\nbase: &s {}\n? *s\n: a\n---\n", "\u{1f600}".repeat(51)));
    let counts = shown.map(|front| (front.fields.dropped(), front.fields.first_dropped().map(str::to_owned)));
    assert_eq!(counts, Ok((2, Some("base".to_owned()))));
}

#[test]
fn a_key_is_judged_without_the_blanks_around_it() {
    let text = format!("---\nk: &s \"{}name\"\n? *s\n: a\n---\n", " ".repeat(300));
    let held = read(&text).map(|front| front.fields.into_values());
    assert_eq!(held, Ok(pairs(&[("name", "a")])));
}

#[test]
fn a_list_of_aliases_that_makes_no_field_counts_against_the_limit() {
    let listed = |count: usize| {
        let text = format!("---\na: &a x\n\"\": &b [{}]\n---\n", vec!["*a"; count].join(", "));
        read(&text).map(|front| front.fields.into_values())
    };
    assert_eq!(listed(4_096), Ok(pairs(&[("a", "x")])));
    assert_eq!(listed(4_097), Err(Unreadable::Anchors));
}

#[test]
fn names_that_aliases_spell_out_are_bounded_as_a_whole() {
    let deep = |count: usize| {
        let path = "p".repeat(190);
        let list = vec!["\"\""; count].join(", ");
        let text = format!("---\nl: &l [{list}]\n{path}: [*l]\n---\n");
        read(&text).map(|front| front.fields.into_values().len())
    };
    assert_eq!(deep(1_300), Ok(0));
    assert_eq!(deep(1_400), Err(Unreadable::Anchors));
}

#[test]
fn a_blank_scalar_repeated_by_aliases_is_no_free_work() {
    let blank = " ".repeat(1 << 20);
    let under = vec!["? *s\n: 1"; 100_000].join("\n");
    let limit = Some("its front matter expands anchors beyond the limit".to_owned());
    for (scalar, keys) in [
        (blank.clone(), under.clone()),
        (format!("x{blank}"), under),
        (blank, format!("\"\": {{{}}}", vec!["*s : 1"; 100_000].join(", "))),
    ] {
        assert_eq!(refusal(&format!("---\nk: &s \"{scalar}\"\n{keys}\n---\n")), limit);
    }
}

#[test]
fn four_thousand_aliases_of_a_blank_or_long_value_cost_no_more_than_one() {
    let blank = " ".repeat(4 << 20);
    for scalar in [blank.clone(), format!("{blank}x")] {
        let text = format!("---\nk: &s \"{scalar}\"\nl: [{}]\nkept: yes\n---\n", vec!["*s"; 4_000].join(", "));
        assert_eq!(read(&text).map(|front| front.fields.into_values()), Ok(pairs(&[("kept", "yes")])));
    }
}

#[test]
fn an_alias_is_charged_once_whether_it_stands_under_an_anchor_or_not() {
    let live = |count: usize| {
        let aliases: Vec<String> = (0..count).map(|number| format!("k{number}: *a")).collect();
        let text = format!("---\na: &a x\nr: &r {{{}}}\n---\n", aliases.join(", "));
        read(&text).map(|front| front.fields.into_values().len())
    };
    assert_eq!(live(4_096), Ok(64));
    assert_eq!(live(4_097), Err(Unreadable::Anchors));
}

#[test]
fn a_value_named_by_an_alias_is_held_up_to_200_bytes_as_it_is_written() {
    let held = |value: &str| {
        let text = format!("---\n\"\": &s \"{value}\"\nv: *s\n---\n");
        read(&text).map(|front| (front.fields.dropped(), front.fields.into_values()))
    };
    let fits = format!(" {} ", "v".repeat(198));
    assert_eq!(held(&fits), Ok((0, pairs(&[("v", fits.as_str())]))));
    assert_eq!(held(&"v".repeat(201)), Ok((1, Vec::new())));
    assert_eq!(held(&"\u{1f600}".repeat(51)), Ok((1, Vec::new())));
    assert_eq!(held(&" ".repeat(300)), Ok((0, Vec::new())));
}

#[test]
fn the_pairs_of_a_mapping_count_each_time_an_alias_brings_them() {
    let twice = |count: usize| {
        let entries: Vec<String> = (0..count).map(|number| format!("k{number}: x")).collect();
        let text = format!("---\nm: &m {{{}}}\none: *m\ntwo: *m\n---\n", entries.join(", "));
        read(&text).map(|front| front.fields.into_values().len())
    };
    assert_eq!(twice(2_047), Ok(64));
    assert_eq!(twice(2_048), Err(Unreadable::Anchors));
}
