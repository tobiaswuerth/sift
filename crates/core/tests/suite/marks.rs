use sift_core::words::{MOST_REPEATED, clipped, folded, terms};

#[test]
fn every_range_of_marks_that_writers_leave_out_is_folded_away() {
    let marks = [
        '\u{300}',
        '\u{36f}',
        '\u{483}',
        '\u{487}',
        '\u{591}',
        '\u{5c7}',
        '\u{610}',
        '\u{6ed}',
        '\u{8d4}',
        '\u{8ff}',
        '\u{1ab0}',
        '\u{1abd}',
        '\u{1dc0}',
        '\u{1dff}',
        '\u{20d0}',
        '\u{20f0}',
        '\u{fb1e}',
        '\u{fe20}',
        '\u{fe2f}',
        '\u{10efd}',
        '\u{10eff}',
    ];
    for mark in marks {
        assert_eq!(folded(&format!("a{mark}b")), "ab", "{mark:?}");
    }
}

#[test]
fn every_range_of_letters_that_cannot_be_seen_is_folded_away() {
    let unseen = [
        '\u{ad}',
        '\u{34f}',
        '\u{61c}',
        '\u{115f}',
        '\u{1160}',
        '\u{17b4}',
        '\u{17b5}',
        '\u{180b}',
        '\u{180f}',
        '\u{200b}',
        '\u{200f}',
        '\u{202a}',
        '\u{202e}',
        '\u{2060}',
        '\u{206f}',
        '\u{3164}',
        '\u{fe00}',
        '\u{fe0f}',
        '\u{feff}',
        '\u{ffa0}',
        '\u{fff0}',
        '\u{fff8}',
        '\u{1bca0}',
        '\u{1bca3}',
        '\u{1d173}',
        '\u{1d17a}',
        '\u{e0000}',
        '\u{e0fff}',
    ];
    for letter in unseen {
        assert_eq!(folded(&format!("a{letter}b")), "ab", "{letter:?}");
    }
}

#[test]
fn a_letter_beside_those_ranges_stays() {
    for letter in ['\u{2ff}', '\u{482}', '\u{590}', '\u{903}', '\u{2010}', '\u{2070}', '\u{3165}', '\u{fff9}'] {
        assert!(folded(&format!("a{letter}b")).chars().count() > 2, "{letter:?}");
    }
    assert_eq!(terms("\u{915}\u{903}"), ["\u{915}\u{903}"]);
}

#[test]
fn a_repeated_text_is_cut_behind_its_hundredth_byte() {
    let whole = "k".repeat(100);
    assert_eq!(clipped(&whole, MOST_REPEATED), whole);
    assert_eq!(clipped(&format!("{whole}k"), MOST_REPEATED), format!("{whole}\u{2026}"));
}
