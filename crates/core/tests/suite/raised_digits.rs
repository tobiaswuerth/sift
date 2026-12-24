use sift_core::query::parsed;
use sift_core::words::{count, level, sequence, terms, unbroken};

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn a_raised_or_lowered_digit_is_kept_by_itself_and_with_the_letters_around_it() {
    assert_eq!(terms("50 m\u{b2}"), ["50", "m", "2", "m2"]);
    assert_eq!(terms("CO\u{2082}-frei"), ["co", "2", "co2", "frei"]);
    assert_eq!(terms("H\u{2082}O"), ["h", "2", "h2", "o", "h2o"]);
    assert_eq!(terms("Ergebnis\u{b9}\u{2074}"), ["ergebnis", "1", "ergebnis1", "4", "ergebnis14"]);
    assert_eq!(terms("m\u{b2}3"), ["m", "2", "m2", "3"]);
    assert_eq!(terms("Cafe\u{301}\u{b2}"), ["cafe", "2", "cafe2"]);
    assert_eq!(terms("C\u{2081}\u{2082}H\u{2082}\u{2082}O\u{2081}\u{2081}").last(), Some(&"c12h22o11".to_owned()));
    let longest = terms(&format!("x{}", "\u{2081}".repeat(40))).into_iter().map(|term| term.len()).max();
    assert_eq!(longest, Some(32));
    assert_eq!(count("50 m\u{b2}"), 3);
}

#[test]
fn every_raised_and_lowered_digit_is_read_as_its_plain_one() {
    for digits in ["\u{2070}\u{b9}\u{b2}\u{b3}\u{2074}\u{2075}\u{2076}\u{2077}\u{2078}\u{2079}", "₀₁₂₃₄₅₆₇₈₉"]
    {
        let named = |digit: char| terms(&format!("x{digit}")).pop();
        let wanted: Vec<_> = ('0'..='9').map(|digit| Some(format!("x{digit}"))).collect();
        assert_eq!(digits.chars().map(named).collect::<Vec<_>>(), wanted);
    }
}

#[test]
fn a_raised_digit_that_follows_no_letter_joins_nothing() {
    for apart in ["10\u{2075}", "m \u{b2}", "\u{b2}m", "(\u{b9})", "s\u{207b}\u{b9}", "10\u{2075}m"] {
        assert_eq!((terms(apart), level(apart)), (sequence(apart), Vec::new()), "{apart}");
    }
}

#[test]
fn a_word_that_a_lines_end_hyphenated_is_kept_whole_beside_a_raised_digit() {
    assert_eq!(terms("CO\u{2082}neutra-\nlen"), ["co", "2", "co2", "neutra", "co2neutra", "len", "neutralen"]);
    assert_eq!(terms("cata-\nlyst\u{b2}"), ["cata", "lyst", "catalyst", "2", "catalyst2"]);
    assert_eq!(unbroken("a cat-\nalyst for CO\u{2082}"), Some(owned(&["a", "catalyst", "for", "co", "2"])));
    assert_eq!(unbroken("50 m\u{b2}"), None);
}

#[test]
fn a_text_with_raised_digits_is_also_read_with_them_on_the_line() {
    assert_eq!(level("50 W/(m\u{b2}K)"), [owned(&["50", "w", "m2", "k"]), owned(&["50", "w", "m2k"])]);
    let both = owned(&["a", "catalyst", "for", "co2"]);
    assert_eq!(level("a cat-\nalyst for CO\u{2082}"), [both.clone(), both]);
    assert_eq!(level("50 m2, a cat-\nalyst"), Vec::<Vec<String>>::new());
}

#[test]
fn a_question_with_a_raised_digit_is_read_as_it_is_written() -> Result<(), Box<dyn std::error::Error>> {
    let query = parsed("CO\u{2082} \"50 m\u{b2}\"")?;
    assert_eq!((query.said, query.phrases), (owned(&["co", "2", "50", "m"]), vec![owned(&["50", "m", "2"])]));
    let refused = parsed("luft -CO\u{2082}").err().map(|refusal| refusal.to_string());
    assert_eq!(refused.as_deref(), Some("`-CO\u{2082}` cannot be left out: only single words can, as -word"));
    Ok(())
}
