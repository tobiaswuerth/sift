use sift_core::query::{Refused, parsed};
use sift_core::words::terms;

fn wanted(text: &str) -> Result<(Vec<String>, Vec<String>), Refused> {
    parsed(text).map(|query| (query.wanted, query.unwanted))
}

fn told(text: &str) -> Option<String> {
    parsed(text).err().map(|refused| refused.to_string())
}

#[test]
fn a_mark_that_cannot_be_seen_hides_no_word_that_leaves_a_phrase_out() {
    let left = |how: &str| Err(Refused::Left(format!("{how}\"red fox\"")));
    for text in ["cats NOT\u{200b} \"red fox\"", "cats N\u{200b}OT \"red fox\"", "cats NOT \u{200b} \"red fox\""] {
        assert_eq!(wanted(text), left("NOT "), "{text:?}");
    }
    for text in ["cats -\u{200b}\"red fox\"", "cats -\u{feff}\u{200b}\"red fox\"", "cats \u{200b}-\"red fox\""] {
        assert_eq!(wanted(text), left("-"), "{text:?}");
    }
}

#[test]
fn a_mark_that_cannot_be_seen_hides_no_word_of_the_notation() {
    let plain = wanted("cats NOT dogs");
    for text in ["cats N\u{200b}OT dogs", "cats OR \u{2060}NOT dogs", "cats -\u{200b}dogs", "cats A\u{ad}ND -dogs"] {
        assert_eq!(wanted(text), plain, "{text:?}");
    }
}

#[test]
fn a_refused_question_is_told_without_what_cannot_be_seen() {
    let refused = [
        ("cats -do\u{200b}*gs", "`-do*gs` cannot be left out"),
        ("cats -\"red\u{200b} fox\"", "`-\"red fox\"` cannot be left out"),
        ("c\u{200b}*", "`c*` is no prefix"),
        ("ca\u{200b}*ts", "`ca*ts` is no prefix"),
    ];
    for (text, begun) in refused {
        assert!(told(text).is_some_and(|told| told.starts_with(begun)), "{text:?}: {:?}", told(text));
    }
}

#[test]
fn a_beginning_of_several_words_is_refused_with_advice() {
    let advice = "sift reads some scripts letter by letter: write it without the *";
    for text in
        ["\u{6771}\u{4eac}*", "\u{3072}\u{3089}*", "\u{6771}\u{4eac}abc*", "ab\u{6771}*", "\u{e44}\u{e17}\u{e22}*"]
    {
        assert_eq!(told(text), Some(format!("`{text}` is more than one word, as {advice}")), "{text}");
    }
}

#[test]
fn a_beginning_is_judged_as_it_is_seen_and_folded() {
    for (text, prefix) in [
        ("\u{30ac}\u{30a4}*", "\u{30ab}\u{3099}\u{30a4}"),
        ("x\u{b2}*", "x2"),
        ("CO\u{2082}*", "co2"),
        ("H\u{2082}O*", "h2o"),
        ("da\u{200b}ta*", "data"),
        ("o\u{2bb}zbek*", "o'zbek"),
        ("o'zb*", "o'zb"),
        ("\u{2bb}okina*", "okina"),
    ] {
        assert_eq!(parsed(text).map(|query| query.prefixes), Ok(vec![prefix.to_owned()]), "{text}");
    }
    assert!(terms("O\u{2bb}zbekiston").iter().any(|term| term.starts_with("o'zbek")));
    for text in ["o'*", "don'*", "''*", "a-b*"] {
        assert_eq!(parsed(text).map(|query| query.prefixes), Err(Refused::Prefix(text.to_owned())), "{text}");
    }
}

#[test]
fn a_word_with_an_apostrophe_at_its_edge_is_said_and_kept_whole() {
    assert_eq!(parsed("\u{2bc}tis").map(|query| query.said), Ok(vec!["tis".to_owned()]));
    let words: Vec<String> = (0..63).map(|number| format!("w{}", "x".repeat(number))).collect();
    let query = parsed(&format!("{} \u{2bc}getUserName", words.join(" ")));
    let last = query.map(|query| (query.wanted.last().cloned(), query.cut));
    assert_eq!(last, Ok((Some("getusername".to_owned()), true)));
}
