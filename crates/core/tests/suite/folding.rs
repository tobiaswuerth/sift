use sift_core::query::{Refused, parsed};
use sift_core::words::{folded, forms, sequence, terms};
use sift_testkit::seeded::Seeded;

#[test]
fn a_mark_that_writers_leave_out_is_folded_away() {
    let pairs = [
        ("Žluťoučký", "zlutoucky"),
        ("Müller", "muller"),
        ("καλημέρα", "καλημερα"),
        ("ещё", "еще"),
        ("за\u{301}мок", "замок"),
        ("שָׁלוֹם", "שלום"),
        ("كِتَابٌ", "كتاب"),
        ("a\u{20d7}", "a"),
    ];
    for (written, plain) in pairs {
        assert_eq!(folded(written), folded(plain), "{written}");
        assert_eq!(folded(written).chars().count(), plain.chars().count(), "{written}");
    }
}

#[test]
fn a_mark_that_makes_another_letter_stays() {
    let pairs = [
        ("काम", "कम"),
        ("कर्म", "करम"),
        ("が", "か"),
        ("パン", "ハン"),
        ("ไม้", "ไม"),
        ("мой", "мои"),
        ("їх", "іх"),
        ("ўсе", "усе"),
    ];
    for (one, other) in pairs {
        assert_ne!(folded(one), folded(other), "{one}");
        assert_ne!(sequence(one), sequence(other), "{one}");
    }
}

#[test]
fn a_letter_kept_with_its_mark_is_one_word_in_capitals_and_with_a_stress_mark_beside_it() {
    assert_eq!(folded("ЙОД"), folded("йод"));
    assert_eq!(folded("ЇЖАК"), folded("їжак"));
    assert_eq!(folded("Ўсе"), folded("ўсе"));
    assert_eq!(folded("й\u{301}"), folded("й"));
    assert_eq!(folded("и\u{301}"), folded("и"));
    assert_eq!(folded("и\u{308}"), folded("и"));
}

#[test]
fn narrow_and_wide_kana_are_one_word() {
    assert_eq!(folded("ｶﾞｲﾄﾞ"), folded("ガイド"));
    assert_ne!(folded("ｶｲﾄﾞ"), folded("ガイド"));
}

#[test]
fn a_word_folds_alike_however_its_marks_are_composed() {
    let letters = ["é", "й", "ї", "ў", "ё", "が", "का", "ά", "ü", "한", "a", "\u{301}", "Z", "أ"];
    let mut random = Seeded::new(0x51f7_0512);
    for _ in 0..400 {
        let length = random.below(8);
        let picks = (0..length).filter_map(|_| letters.get(usize::try_from(random.below(14)).unwrap_or(0)));
        let word: String = picks.copied().collect();
        let folds: Vec<String> = forms(&word).iter().map(|form| folded(form)).collect();
        assert_eq!(folds, [folded(&word), folded(&word)], "{word:?}");
        assert_eq!(folded(&folded(&word)), folded(&word), "{word:?}");
    }
}

#[test]
fn a_word_is_parted_alike_whether_its_marks_are_composed_or_not() {
    let whole = ["cafe", "menu", "cafemenu"];
    assert_eq!(terms("caf\u{e9}Menu"), whole);
    assert_eq!(terms("cafe\u{301}Menu"), whole);
    assert_eq!(terms("cafe\u{301}\u{302}Menu"), whole);
    assert_eq!(terms("e\u{301}2"), ["e", "2", "e2"]);
    assert_eq!(terms("HTTPE\u{301}cran"), ["http", "ecran", "httpecran"]);
}

#[test]
fn a_prefix_may_hold_the_marks_that_stay_and_needs_two_letters_beside_them() {
    let prefixes = |text: &str| parsed(text).map(|query| query.prefixes);
    for (text, kept) in [("ガイ*", "カ\u{3099}イ"), ("чай*", "чаи\u{306}"), ("कम्*", "कम्"), ("caf\u{e9}*", "cafe")]
    {
        assert_eq!(prefixes(text), Ok(vec![kept.to_owned()]), "{text}");
    }
    for short in ["й*", "ガ*", "कि*", "\u{3099}\u{3099}*"] {
        assert_eq!(prefixes(short), Err(Refused::Prefix(short.to_owned())), "{short}");
    }
}
