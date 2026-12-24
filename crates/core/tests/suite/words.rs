use sift_core::query::{MOST_TERMS, Query, Refused, holds, parsed};
use sift_core::score::{impact, rarity, weighed};
use sift_core::words::{apart, count, folded, forms, sentences, sequence, starts, terms, unbroken};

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
fn a_word_hyphenated_at_a_lines_end_is_kept_by_its_parts_and_whole() {
    assert_eq!(terms("an exam-\nple of"), ["an", "exam", "ple", "example", "of"]);
    assert_eq!(terms("exam-\r\nple"), ["exam", "ple", "example"]);
    assert_eq!(terms("exam- \n\t ple"), ["exam", "ple", "example"]);
    assert_eq!(terms("exam\u{2010}\nple"), ["exam", "ple", "example"]);
    assert_eq!(terms("exam\u{ad}\nple"), ["exam", "ple", "example"]);
    assert_eq!(terms("inter-\nnatio-\nnal"), ["inter", "natio", "internatio", "nal", "international"]);
    assert_eq!(terms("\u{dc}ber-\nma\u{df}"), ["uber", "mass", "ubermass"]);
    assert_eq!(terms("getUser-\nname"), ["get", "user", "getuser", "name", "getusername"]);
}

#[test]
fn a_hyphen_that_breaks_no_word_at_a_lines_end_joins_nothing() {
    assert_eq!(terms("Smith-\nJones"), ["smith", "jones"]);
    assert_eq!(terms("2020-\n21"), ["2020", "21"]);
    assert_eq!(terms("COVID-\nrelated"), ["covid", "related"]);
    assert_eq!(terms("exam-ple"), ["exam", "ple"]);
    assert_eq!(terms("exam- ple"), ["exam", "ple"]);
    assert_eq!(terms("exam -\nple"), ["exam", "ple"]);
    assert_eq!(terms("exam--\nple"), ["exam", "ple"]);
    assert_eq!(terms("exam-\n\nple"), ["exam", "ple"]);
    assert_eq!(terms("exam\nple"), ["exam", "ple"]);
    assert_eq!(terms("exam\u{ad} ple"), ["exam", "ple"]);
    assert_eq!(terms("-\nple"), ["ple"]);
}

#[test]
fn the_words_of_a_text_are_also_read_with_those_a_line_broke_written_whole() {
    assert_eq!(unbroken("an exam-\nple of"), Some(owned(&["an", "example", "of"])));
    assert_eq!(unbroken("inter-\nnatio-\nnal law"), Some(owned(&["international", "law"])));
    assert_eq!(unbroken("an example of"), None);
    assert_eq!(unbroken("Smith-\nJones"), None);
    assert_eq!(unbroken(""), None);
    assert_eq!(sequence("an exam-\nple of"), ["an", "exam", "ple", "of"]);
}

#[test]
fn words_sentences_and_word_starts_are_counted_as_the_text_holds_them() {
    assert_eq!(count("one two, three"), 3);
    assert_eq!(count(""), 0);
    let found: Vec<(usize, &str)> =
        sentences("One. Two three.").iter().map(|sentence| (sentence.offset, sentence.text)).collect();
    assert_eq!(found, [(0, "One. "), (5, "Two three.")]);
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
    assert_eq!(rarity(3, 1).to_bits(), (2.5_f64 / 1.5).ln_1p().to_bits());
    assert_eq!(rarity(u64::MAX, 0).to_bits(), rarity(u64::from(u32::MAX), 0).to_bits());
    assert_eq!(weighed(1.5, 4).to_bits(), 6.0_f64.to_bits());
}

fn owned(terms: &[&str]) -> Vec<String> {
    terms.iter().map(|term| (*term).to_owned()).collect()
}

fn query(wanted: &[&str], unwanted: &[&str], plain: &str) -> Query {
    let said = owned(wanted);
    Query { wanted: owned(wanted), unwanted: owned(unwanted), said, plain: plain.to_owned(), ..Query::default() }
}

#[test]
fn a_query_ranks_its_words_and_leaves_out_what_a_minus_names() {
    assert_eq!(parsed("VPN access vpn"), Ok(query(&["vpn", "access"], &[], "VPN access vpn")));
    assert_eq!(parsed("alpha OR beta -Gamma"), Ok(query(&["alpha", "beta"], &["gamma"], "alpha beta")));
    assert_eq!(parsed("word - -!"), Ok(query(&["word"], &[], "word")));
    assert_eq!(parsed("tunn* client").map(|found| found.plain), Ok("tunn client".to_owned()));
    assert_eq!(parsed("-x* word").map(|found| found.unwanted), Err(sift_core::query::Refused::Left("-x*".to_owned())));
}

#[test]
fn a_dotted_word_is_wanted_by_its_parts_and_said_whole() {
    let expected = Query {
        wanted: owned(&["3", "12", "4", "3.12.4"]),
        unwanted: owned(&["snake_case"]),
        said: owned(&["3.12.4"]),
        plain: "3.12.4".to_owned(),
        ..Query::default()
    };
    assert_eq!(parsed("3.12.4 -snake_case"), Ok(expected));
}

#[test]
fn a_camel_case_word_is_wanted_by_its_parts_and_whole_in_words_and_phrases() {
    let expected = Query {
        wanted: owned(&["get", "user", "getuser", "name"]),
        phrases: vec![owned(&["getuser", "name"])],
        said: owned(&["getuser", "name"]),
        plain: "getUser getUser name".to_owned(),
        ..Query::default()
    };
    assert_eq!(parsed("getUser \"getUser name\""), Ok(expected));
}

#[test]
fn a_quoted_phrase_is_kept_in_order_and_its_words_are_wanted_too() {
    let expected = Query {
        wanted: owned(&["say", "exactly", "this"]),
        phrases: vec![owned(&["exactly", "this"])],
        said: owned(&["say", "exactly", "this"]),
        plain: "say Exactly THIS".to_owned(),
        ..Query::default()
    };
    assert_eq!(parsed("say \"Exactly THIS\""), Ok(expected));
    let two = parsed("\"red fox\" \"blue fox\" tail").map(|found| (found.phrases, found.wanted));
    assert_eq!(
        two,
        Ok((vec![owned(&["red", "fox"]), owned(&["blue", "fox"])], owned(&["red", "fox", "blue", "tail"])))
    );
    assert_eq!(parsed("\"  !? \" word"), Ok(query(&["word"], &[], "word")));
    assert_eq!(parsed("\"\" \"\"word"), Ok(query(&["word"], &[], "word")));
}

#[test]
fn a_prefix_is_kept_folded_and_without_duplicates() {
    let found = parsed("Pre* pre* word");
    assert_eq!(found.map(|query| query.prefixes), Ok(owned(&["pre"])));
    let only = parsed("caf\u{e9}*");
    assert_eq!(only.map(|query| (query.prefixes, query.wanted)), Ok((owned(&["cafe"]), Vec::new())));
}

#[test]
fn a_query_that_cannot_be_answered_says_what_to_write_instead() {
    assert_eq!(parsed("  "), Err(Refused::Empty));
    assert_eq!(parsed("OR -only"), Err(Refused::Empty));
    assert_eq!(parsed("\"\""), Err(Refused::Empty));
    assert_eq!(parsed("say \"open"), Err(Refused::Unclosed));
    assert_eq!(parsed("a \"b\" \"c"), Err(Refused::Unclosed));
    assert_eq!(parsed("a -\"no way\""), Err(Refused::Left("-\"no way\"".to_owned())));
    assert_eq!(parsed("x* word"), Err(Refused::Prefix("x*".to_owned())));
    assert_eq!(parsed("*"), Err(Refused::Prefix("*".to_owned())));
    assert_eq!(parsed("a_b* word"), Err(Refused::Prefix("a_b*".to_owned())));
    assert_eq!(parsed("a.b* word"), Err(Refused::Prefix("a.b*".to_owned())));
}

#[test]
fn a_query_of_more_than_the_most_terms_is_searched_by_words_for_its_beginning_and_meant_whole() -> Result<(), Refused> {
    let words = |count: usize| {
        let names = ('a'..='z').flat_map(|first| ('a'..='z').map(move |second| format!("{first}{second}")));
        names.take(count).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(MOST_TERMS, 64);
    let fits = parsed(&words(64))?;
    assert_eq!((fits.wanted.len(), fits.cut), (64, false));
    let long = parsed(&words(90))?;
    assert_eq!((long.wanted, long.plain, long.cut), (parsed(&words(64))?.wanted, words(90), true));
    let operated = parsed(&format!("{} -x -y pre*", words(63)))?;
    assert_eq!((operated.wanted.len(), operated.unwanted.len(), operated.prefixes.len()), (63, 2, 1));
    let crowded = parsed(&format!("{} pre* -x pro*", words(63)))?;
    assert_eq!((crowded.prefixes, crowded.unwanted, crowded.cut), (owned(&["pre"]), owned(&["x"]), true));
    let quoted = parsed(&format!("{} \"x y\" z", words(63)))?;
    assert_eq!((quoted.wanted.len(), quoted.phrases.len(), quoted.cut), (64, 1, true));
    let after = parsed(&format!("{} \"x y\" -z", words(90)))?;
    assert_eq!((after.phrases, after.unwanted, after.plain.ends_with(" x y")), (Vec::new(), owned(&["z"]), true));
    let one: String = ('A'..='Z').flat_map(|upper| ('a'..='c').map(move |lower| format!("{upper}{lower}"))).collect();
    let piece = parsed(&one)?;
    let whole = one.to_lowercase();
    assert_eq!((piece.wanted.len(), piece.said, piece.cut), (64, vec![whole.clone()], true));
    assert_eq!(piece.wanted.iter().take(2).collect::<Vec<_>>(), [whole.as_str(), "aa"]);
    let tight = parsed(&format!("{} getUser", words(63)))?;
    assert_eq!((tight.wanted.last().map(String::as_str), tight.cut), (Some("getuser"), true));
    let fitting = parsed(&format!("{} getUser", words(61)))?;
    assert_eq!((fitting.wanted.get(61..), fitting.cut), (Some(&owned(&["get", "user", "getuser"])[..]), false));
    Ok(())
}

#[test]
fn a_phrase_that_begins_behind_the_first_64_words_is_not_applied_and_a_flag_tells() -> Result<(), Refused> {
    let names = || ('a'..='z').flat_map(|first| ('a'..='z').map(move |second| format!("{first}{second}")));
    let filler = |count: usize| names().take(count).collect::<Vec<_>>().join(" ");
    let asked = |text: String| parsed(&text).map(|query| (query.phrases.len(), query.phrases_behind));
    assert_eq!(asked(format!("{} \"x y\"", filler(62)))?, (1, 0));
    assert_eq!(asked(format!("{} \"x y\"", filler(63)))?, (1, 0));
    assert_eq!(asked(format!("{} \"x y\"", filler(64)))?, (0, 1));
    assert_eq!(asked(format!("{} \"ab ac\"", filler(64)))?, (1, 0));
    assert_eq!(asked(format!("{} \"ab ac\"", filler(65)))?, (0, 1));
    assert_eq!(asked(format!("\"x y\" {} \"x y\"", filler(65)))?, (1, 0));
    Ok(())
}

#[test]
fn a_phrase_counts_once_however_often_it_is_quoted() -> Result<(), Refused> {
    let quoted = parsed(&"\"a b\" \"B a\" ".repeat(500))?;
    let once = [["a", "b"], ["b", "a"]].map(|phrase| phrase.map(str::to_owned).to_vec());
    assert_eq!((quoted.phrases, quoted.cut), (once.to_vec(), false));
    Ok(())
}

#[test]
fn the_first_64_words_in_quotes_are_checked_as_phrases_and_a_flag_tells_of_the_rest() -> Result<(), Refused> {
    let named = |number: usize| {
        let mut names = ('a'..='z').flat_map(|first| ('a'..='z').map(move |second| format!("w{first}{second}")));
        names.nth(number).unwrap_or_default()
    };
    let turned = |count: usize| {
        let phrases: Vec<String> = (0..count).map(|number| format!("\"a {}\"", named(number))).collect();
        phrases.join(" ")
    };
    let fits = parsed(&turned(32))?;
    assert_eq!((fits.phrases.len(), fits.wanted.len(), fits.quotes_cut), (32, 33, false));
    let long = parsed(&turned(33))?;
    assert_eq!((long.phrases, long.wanted.len(), long.quotes_cut), (fits.phrases, 34, true));
    assert!(!long.cut);
    let whole = format!("\"{}\"", (0..64).map(named).collect::<Vec<_>>().join(" "));
    assert_eq!(parsed(&whole).map(|query| (query.phrases.len(), query.quotes_cut)), Ok((1, false)));
    let same = format!("\"{}\"", vec!["a"; 65].join(" "));
    let same = parsed(&same)?;
    assert_eq!((same.phrases, same.quotes_cut), (vec![vec!["a".to_owned(); 64]], true));
    Ok(())
}

#[test]
fn every_refusal_says_what_to_write_instead() {
    assert_eq!(Refused::Empty.to_string(), "the query holds no word to search for: give at least one word");
    assert_eq!(Refused::Unclosed.to_string(), "a quote is not closed: close it, or leave it out");
    let left = Refused::Left("-\"a b\"".to_owned()).to_string();
    assert_eq!(left, "`-\"a b\"` cannot be left out: only single words can, as -word");
    let short = Refused::Prefix("x*".to_owned()).to_string();
    assert_eq!(short, "`x*` is no prefix sift can search: write at least 2 letters or digits and end them with one *");
    let long = "\u{e9}".repeat(1_000);
    for refused in [Refused::Left(format!("-{long}*")), Refused::Prefix(format!("{long}*x"))] {
        assert!(refused.to_string().len() < 250, "{refused}");
    }
    assert!(Refused::Prefix(format!("{long}*x")).to_string().contains("\u{e9}\u{2026}` is no prefix"));
}

#[test]
fn whole_words_are_folded_without_their_parts() {
    assert_eq!(sequence("Red-Fox, getUser 3.12"), ["red", "fox", "getuser", "3.12"]);
    assert_eq!(sequence(" ... "), Vec::<String>::new());
    assert_eq!(folded("\u{c4}rger"), "arger");
}

#[test]
fn a_phrase_is_held_where_its_words_follow_each_other() {
    let words = owned(&["a", "b", "c", "b"]);
    assert!(holds(&words, &owned(&["b", "c"])));
    assert!(holds(&words, &owned(&["a", "b", "c", "b"])));
    assert!(holds(&words, &owned(&["b"])));
    assert!(!holds(&words, &owned(&["c", "b", "a"])));
    assert!(!holds(&words, &owned(&["a", "c"])));
    assert!(!holds(&words, &owned(&["a", "b", "c", "b", "x"])));
    assert!(!holds(&words, &[]));
    assert!(!holds(&[], &owned(&["a"])));
}

#[test]
fn the_distance_between_words_counts_a_swap_of_neighbours_once() {
    assert_eq!(apart("same", "same"), 0);
    assert_eq!(apart("", ""), 0);
    assert_eq!(apart("abc", ""), 3);
    assert_eq!(apart("", "ab"), 2);
    assert_eq!(apart("form", "from"), 1);
    assert_eq!(apart("ab", "ba"), 1);
    assert_eq!(apart("color", "colour"), 1);
    assert_eq!(apart("colour", "color"), 1);
    assert_eq!(apart("cat", "cut"), 1);
    assert_eq!(apart("kitten", "sitten"), 1);
    assert_eq!(apart("vpn", "wan"), 2);
    assert_eq!(apart("abcd", "badc"), 2);
    assert_eq!(apart("abcd", "acbd"), 1);
}

#[test]
fn the_distance_between_words_counts_inserts_and_letters_not_bytes() {
    assert_eq!(apart("abc", "xaybzc"), 3);
    assert_eq!(apart("caf\u{e9}", "cafe"), 1);
    assert_eq!(apart("ca", "abc"), 3);
}

#[test]
fn folding_maps_compatibility_forms_and_drops_invisible_marks() {
    assert_eq!(folded("ｚｅｂｒａ"), "zebra");
    assert_eq!(folded("zeb\u{ad}ra"), "zebra");
    assert_eq!(folded("zeb\u{200b}ra"), "zebra");
    assert_eq!(folded("ﬁle"), "file");
    assert_eq!(terms("ｚｅｂｒａ zeb\u{ad}ra"), ["zebra", "zebra"]);
}

#[test]
fn and_is_left_aside_and_not_leaves_out_the_next_word() {
    let found = parsed("alpha NOT beta AND gamma").map(|query| (query.wanted, query.unwanted));
    assert_eq!(found, Ok((owned(&["alpha", "gamma"]), owned(&["beta"]))));
    assert_eq!(parsed("alpha NOT \"beta gamma\""), Err(Refused::Left("NOT \"beta gamma\"".to_owned())));
    assert_eq!(parsed("alpha NOT").map(|query| query.unwanted), Ok(Vec::new()));
}

#[test]
fn eszett_and_final_sigma_fold_as_unicode_case_folding_does() {
    assert_eq!(folded("Straße"), "strasse");
    assert_eq!(folded("STRAẞE"), "strasse");
    assert_eq!(folded("Strasse"), "strasse");
    assert_eq!(folded("οδός"), folded("ΟΔΟΣ"));
    assert_eq!(terms("Maßnahme Massnahme"), ["massnahme", "massnahme"]);
}

#[test]
fn a_text_is_given_composed_and_decomposed() {
    assert_eq!(forms("\u{e9}"), ["\u{e9}".to_owned(), "e\u{301}".to_owned()]);
}

#[test]
fn marks_that_steer_direction_or_join_are_not_part_of_a_word() {
    let marked = "alphaone\u{200e} betatwo\u{200f} gammathree\u{2066} deltafour\u{2069} \u{202b}hello\u{202c}";
    assert_eq!(terms(marked), ["alphaone", "betatwo", "gammathree", "deltafour", "hello"]);
    assert_eq!(folded("se\u{34f}e\u{e0001}n\u{180e}"), "seen");
}

#[test]
fn rarity_weighs_the_passages_without_the_word_against_those_with_it() {
    assert_eq!(rarity(10, 3).to_bits(), (7.5_f64 / 3.5).ln_1p().to_bits());
}
