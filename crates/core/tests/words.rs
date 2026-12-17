use sift_core::query::{Query, Refused, parsed};
use sift_core::score::{impact, rarity, weighed};
use sift_core::words::{count, sentences, starts, terms};

#[test]
fn words_are_folded_without_case_or_diacritics() {
    assert_eq!(terms("Hello WORLD"), ["hello", "world"]);
    assert_eq!(terms("Café Zürich"), ["cafe", "zurich"]);
    assert_eq!(terms("cafe\u{301}"), ["cafe"]);
    assert_eq!(terms("  ... !").len(), 0);
}

#[test]
fn a_word_with_inner_structure_is_kept_whole_and_by_its_parts() {
    assert_eq!(terms("getUserName"), ["get", "user", "name", "getusername"]);
    assert_eq!(terms("snake_case"), ["snake", "case", "snake_case"]);
    assert_eq!(terms("HTTPServer2"), ["http", "server", "2", "httpserver2"]);
    assert_eq!(terms("3.12.4"), ["3", "12", "4", "3.12.4"]);
    assert_eq!(terms("a_\u{301}_b"), ["a", "b", "a__b"]);
    assert_eq!(terms("ABC"), ["abc"]);
}

#[test]
fn words_sentences_and_word_starts_are_counted_as_the_text_holds_them() {
    assert_eq!(count("one two, three"), 3);
    assert_eq!(count(""), 0);
    assert_eq!(sentences("One. Two three."), [(0, "One. "), (5, "Two three.")]);
    assert_eq!(starts("ab  cd e"), [0, 4, 7]);
}

#[test]
fn an_impact_grows_with_occurrences_and_shrinks_with_length() {
    assert_eq!(impact(0, 100, 200), 0);
    assert!(impact(1, 100, 200) >= 1);
    assert!(impact(1, 100, 200) < impact(2, 100, 200));
    assert!(impact(2, 100, 200) < impact(8, 100, 200));
    assert!(impact(2, 400, 200) < impact(2, 100, 200));
    assert_eq!(impact(1, 200, 200), 116);
    assert_eq!(impact(1, 0, 0), 197);
    assert_eq!(impact(u32::MAX, 0, u32::MAX), 255);
    assert_eq!(impact(u32::MAX, u32::MAX, u32::MAX), 255);
    assert_eq!(impact(1, u32::MAX, 1), 1);
}

#[test]
fn a_term_is_rarer_the_fewer_passages_hold_it() {
    assert!(rarity(1000, 1) > rarity(1000, 10));
    assert!(rarity(1000, 10) > rarity(1000, 1000));
    assert!(rarity(1000, 1000) > 0.0);
    assert_eq!(rarity(10, 50).to_bits(), rarity(10, 10).to_bits());
    assert_eq!(rarity(3, 1).to_bits(), (1.0_f64 + 2.5 / 1.5).ln().to_bits());
    assert_eq!(rarity(u64::MAX, 0).to_bits(), rarity(u64::from(u32::MAX), 0).to_bits());
    assert_eq!(weighed(1.5, 4).to_bits(), 6.0_f64.to_bits());
}

fn query(wanted: &[&str], unwanted: &[&str]) -> Query {
    let owned = |terms: &[&str]| terms.iter().map(|term| (*term).to_owned()).collect();
    Query { wanted: owned(wanted), unwanted: owned(unwanted) }
}

#[test]
fn a_query_ranks_its_words_and_leaves_out_what_a_minus_names() {
    assert_eq!(parsed("VPN access vpn"), Ok(query(&["vpn", "access"], &[])));
    assert_eq!(parsed("alpha OR beta -Gamma"), Ok(query(&["alpha", "beta"], &["gamma"])));
    assert_eq!(parsed("getUser -snake_case"), Ok(query(&["get", "user", "getuser"], &["snake_case"])));
    assert_eq!(parsed("word - -!"), Ok(query(&["word"], &[])));
}

#[test]
fn a_query_that_cannot_be_answered_says_what_to_write_instead() {
    assert_eq!(parsed("  "), Err(Refused::Empty));
    assert_eq!(parsed("OR -only"), Err(Refused::Empty));
    assert_eq!(parsed("say \"exactly this\""), Err(Refused::Quoted));
    assert_eq!(parsed("pre* fix"), Err(Refused::Prefix("pre*".to_owned())));
    assert_eq!(Refused::Empty.to_string(), "the query holds no word to search for: give at least one word");
    assert!(Refused::Quoted.to_string().ends_with("leave the quotes out"));
    let prefix = Refused::Prefix("pre*".to_owned()).to_string();
    assert_eq!(prefix, "`pre*` asks for a prefix, which is not searchable yet: write the whole word");
}
