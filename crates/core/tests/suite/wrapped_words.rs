use sift_core::query::{Refused, holds, parsed};
use sift_core::words::{count, folded, sequence, starts, terms, unbroken, written};

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn assert_cut(text: &str, words: &[&str]) {
    let cut: Vec<&str> = written(text).collect();
    assert_eq!(cut, words, "{text:?}");
    let placed: Vec<Option<&str>> =
        starts(text).iter().zip(words).map(|(start, word)| text.get(*start..)?.get(..word.len())).collect();
    assert_eq!(placed, words.iter().map(|word| Some(*word)).collect::<Vec<_>>(), "{text:?}");
    assert_eq!((starts(text).len(), sequence(text).len()), (words.len(), words.len()), "{text:?}");
    assert_eq!(count(text), u32::try_from(words.len()).unwrap_or(0), "{text:?}");
}

#[test]
fn a_name_wrapped_in_underscores_is_kept_whole_and_without_them() {
    assert_eq!(terms("__init__"), ["init", "__init__"]);
    assert_eq!(terms("_private"), ["private", "_private"]);
    assert_eq!(terms("id_"), ["id", "id_"]);
    assert_eq!(terms("plain Word"), ["plain", "word"]);
}

#[test]
fn a_question_for_a_name_meets_it_wrapped_and_leaves_it_out() {
    let held = terms("def __init__(self):");
    let asked = |text: &str| parsed(text).map(|query| (query.wanted, query.unwanted, query.phrases));
    assert_eq!(asked("init"), Ok((owned(&["init"]), Vec::new(), Vec::new())));
    assert_eq!(asked("def -init"), Ok((owned(&["def"]), owned(&["init"]), Vec::new())));
    assert!(held.contains(&"init".to_owned()));
    let phrase = sequence("def __init__");
    assert_eq!(asked("\"def __init__\""), Ok((owned(&["def", "init", "__init__"]), Vec::new(), vec![phrase.clone()])));
    assert!(holds(&sequence("def __init__(self):"), &phrase));
    assert!(!holds(&sequence("def __init__(self):"), &sequence("def init")));
}

#[test]
fn an_apostrophe_is_one_mark_however_it_is_written() {
    for mark in ['\u{2018}', '\u{2019}', '\u{2bb}', '\u{2bc}', '\u{ff07}'] {
        let word = format!("don{mark}t");
        assert_eq!(folded(&word), "don't", "{mark:?}");
        assert_eq!(terms(&word), ["don", "t", "don't"], "{mark:?}");
        assert_eq!(sequence(&format!("{word} panic")), sequence("don't panic"), "{mark:?}");
        assert_eq!(parsed(&format!("a -{word}")).map(|query| query.unwanted), Ok(owned(&["don't"])), "{mark:?}");
    }
}

#[test]
fn an_apostrophe_at_the_edge_of_a_word_is_no_part_of_it() {
    for text in ["'tis", "\u{2019}tis", "\u{2bc}tis", "\u{2bb}tis", "tis\u{2bc}"] {
        assert_eq!((terms(text), sequence(text)), (owned(&["tis"]), owned(&["tis"])), "{text:?}");
    }
    assert_eq!(sequence("\u{5d2}'"), sequence("\u{5d2}\u{2019}"));
}

#[test]
fn a_prime_is_no_apostrophe() {
    assert_eq!(terms("5\u{2032} 6\u{2033}"), ["5", "6"]);
    assert_ne!(folded("den\u{2b9}"), folded("den'"));
}

#[test]
fn a_narrow_space_parts_words_as_every_other_space_does() {
    assert_cut("Bonjour\u{202f}! \u{c7}a va\u{202f}?", &["Bonjour", "\u{c7}a", "va"]);
    assert_cut("\u{ab}\u{202f}oui\u{202f}\u{bb}", &["oui"]);
    assert_cut("a\u{202f}\u{202f}b\u{202f}_\u{202f}c", &["a", "b", "c"]);
    assert_eq!(terms("Bonjour\u{202f}! \u{c7}a va\u{202f}?"), ["bonjour", "ca", "va"]);
    assert_eq!(sequence("100\u{202f}km"), ["100", "km"]);
    let phrase = |text: &str| parsed(text).map(|query| query.phrases.concat());
    assert_eq!(phrase("\"\u{c7}a va\""), Ok(sequence("\u{c7}a va\u{202f}?")));
    assert_eq!(phrase("\"100\u{202f}km\""), Ok(owned(&["100", "km"])));
}

#[test]
fn every_space_of_unicode_parts_words() {
    let spaces = ['\u{a0}', '\u{1680}', '\u{2007}', '\u{202f}', '\u{205f}', '\u{3000}'];
    for space in spaces.into_iter().chain('\u{2000}'..='\u{200b}') {
        assert_cut(&format!("10{space}000{space}km"), &["10", "000", "km"]);
    }
}

#[test]
fn a_letter_that_is_written_as_a_space_and_a_mark_puts_no_space_into_a_word() {
    assert_eq!(sequence("\u{30ab}\u{309b}"), sequence("\u{30ac}"));
    assert_eq!(sequence("\u{fdfa}").concat().split_whitespace().count(), 1);
}

#[test]
fn a_word_that_folds_to_nothing_is_no_word() {
    assert_cut("fox \u{3164} den", &["fox", "den"]);
    assert_cut("\u{5b0} \u{64e} \u{2bc} \u{fe70}", &[]);
    assert_eq!(terms("fox \u{3164} den"), ["fox", "den"]);
    assert_eq!(parsed("\u{3164}").map(|query| query.wanted), Err(Refused::Empty));
    assert_eq!(parsed("\"\u{3164} \u{3164}\"").map(|query| query.wanted), Err(Refused::Empty));
    assert_eq!(parsed("\"fox \u{3164} den\"").map(|query| query.phrases), Ok(vec![owned(&["fox", "den"])]));
}

#[test]
fn a_word_broken_over_more_than_eight_lines_is_joined_anew() {
    let eight = ["ab"; 8];
    assert_eq!(unbroken(&eight.join("-\n")), Some(vec![eight.concat()]));
    assert_eq!(unbroken(&["ab"; 10].join("-\n")), Some(vec![eight.concat(), "abab".to_owned()]));
    let found = terms(&["ab"; 1_000].join("-\n"));
    assert_eq!(found.iter().map(String::len).max(), Some(16));
    assert_eq!(found.last(), Some(&eight.concat()));
}

#[test]
fn a_letter_alone_is_a_word_exactly_where_its_folding_leaves_a_letter() {
    let letters = ('\u{80}'..=char::MAX).filter(|letter| letter.is_alphanumeric());
    let wrong = letters.filter(|letter| {
        let text = letter.to_string();
        let left = folded(&text).chars().any(|left| !left.is_whitespace() && left != '\'');
        left != (written(&text).count() == 1)
    });
    assert_eq!(wrong.collect::<String>(), "");
}
