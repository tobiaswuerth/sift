use std::collections::{BTreeMap, BTreeSet};

use sift_core::counted_terms::{CountedTerm, counted_terms};
use sift_core::num::thin;
use sift_core::word_places::WordPlace;
use sift_core::words::{sequence, written};

const WRITTEN_AS_THEY_STAND: [&str; 30] = [
    "Hello WORLD hello",
    "getUserName",
    "snake_case HTTPServer2 3.12.4",
    "a_\u{301}_b",
    "an exam-\nple of",
    "exam-\r\nple",
    "exam- \n\t ple",
    "exam\u{2010}\nple",
    "exam\u{ad}\nple",
    "inter-\nnatio-\nnal",
    "\u{dc}ber-\nma\u{df}",
    "getUser-\nname",
    "Smith-\nJones 2020-\n21 COVID-\nrelated",
    "exam-ple exam- ple exam -\nple exam--\nple exam-\n\nple",
    "exam\u{ad} ple -\nple",
    "zeb\u{ad}ra",
    "l\u{2019}eau d'or rock'n'roll 'quoted' o\u{2bc}clock",
    "50 m\u{b2} CO\u{2082}-frei",
    "H\u{2082}O Ergebnis\u{b9}\u{2074}",
    "C\u{2081}\u{2082}H\u{2082}\u{2082}O\u{2081}\u{2081}",
    "10\u{2075}m s\u{207b}\u{b9} \u{b2}m",
    "50 W/(m\u{b2}K) m\u{b2}3 Cafe\u{301}\u{b2}",
    "CO\u{2082}neutra-\nlen",
    "cata-\nlyst\u{b2}",
    "o2 H\u{2082}O\u{2082}",
    "10\u{202f}000\u{202f}km",
    "fox \u{3164} den",
    "x\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\
     \u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\
     \u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}\u{2081}",
    "ab-\nab-\nab-\nab-\nab-\nab-\nab-\nab-\nab-\nab",
    "  ... !",
];

fn places(found: &[WordPlace]) -> BTreeSet<WordPlace> {
    found.iter().copied().collect()
}

const fn at(start: u32) -> WordPlace {
    WordPlace { start, span: 1 }
}

const fn spanning(start: u32, span: u32) -> WordPlace {
    WordPlace { start, span }
}

fn standing(parts: &[&str], term: &str) -> Vec<WordPlace> {
    counted_terms(parts).remove(term).map_or_default(|counted| counted.places.into_iter().collect())
}

fn listed(parts: &[&str]) -> Vec<String> {
    let counted = counted_terms(parts).into_iter();
    let mut listed: Vec<String> = counted
        .flat_map(|(term, CountedTerm { places, .. })| {
            places.into_iter().map(move |place| format!("{} {}+{term}", place.start, place.span))
        })
        .collect();
    listed.sort_unstable();
    listed
}

#[test]
fn a_word_written_twice_has_two_places() {
    let counted = counted_terms(&["ferry cargo ferry"]);
    assert_eq!(counted.get("ferry"), Some(&CountedTerm { held: 2, places: places(&[at(0), at(2)]) }));
    assert_eq!(counted.get("cargo"), Some(&CountedTerm { held: 1, places: places(&[at(1)]) }));
}

#[test]
fn a_word_broken_over_a_lines_end_spans_two_words_and_each_half_has_its_own_place() {
    assert_eq!(listed(&["exam-\nple of"]), ["0 1+exam", "0 2+example", "1 1+ple", "2 1+of"]);
}

#[test]
fn a_piece_of_a_word_has_no_place() {
    assert_eq!(listed(&["getUser get"]), ["0 1+getuser", "1 1+get"]);
    assert_eq!(counted_terms(&["getUser"]).get("user"), Some(&CountedTerm { held: 1, places: places(&[]) }));
}

#[test]
fn the_headings_stand_behind_the_text_after_a_gap_and_beside_each_other() {
    assert_eq!(
        listed(&["a quay", "Harbor Rules Night Mooring"]),
        ["0 1+a", "1 1+quay", "3 1+harbor", "4 1+rules", "5 1+night", "6 1+mooring"]
    );
}

#[test]
fn a_heading_over_an_empty_text_stands_behind_the_gap() {
    assert_eq!(listed(&["", "Night Mooring"]), ["1 1+night", "2 1+mooring"]);
}

#[test]
fn a_respelled_form_is_held_once_more_at_its_place_by_a_passage_that_writes_it_too() {
    let counted = counted_terms(&["o2 H\u{2082}O\u{2082}"]);
    assert_eq!(counted.get("o2"), Some(&CountedTerm { held: 2, places: places(&[at(0), spanning(3, 2)]) }));
    assert_eq!(standing(&["o2 H\u{2082}O\u{2082}"], "h2"), [spanning(1, 2)]);
}

#[test]
fn a_form_that_only_a_respelling_gives_is_a_term_of_the_passage() {
    let counted = counted_terms(&["H\u{2082}O\u{2082}"]);
    assert_eq!(counted.get("o2"), Some(&CountedTerm { held: 1, places: places(&[spanning(2, 2)]) }));
    assert_eq!(counted.get("h2"), Some(&CountedTerm { held: 1, places: places(&[spanning(0, 2)]) }));
}

#[test]
fn a_respelled_form_of_one_part_adds_its_place_to_a_term_of_the_other() {
    assert_eq!(standing(&["o2", "H\u{2082}O\u{2082}"], "o2"), [at(0), spanning(4, 2)]);
    assert_eq!(standing(&["H\u{2082}O\u{2082}", "o2"], "o2"), [spanning(2, 2), at(5)]);
}

#[test]
fn a_word_broken_behind_a_raised_digit_is_placed_alone_and_with_what_it_is_glued_to() {
    assert_eq!(
        listed(&["CO\u{2082}neutra-\nlen"]),
        ["0 1+co", "0 2+co2", "0 3+co2neutra", "0 4+co2neutralen", "1 1+2", "2 1+neutra", "2 2+neutralen", "3 1+len"]
    );
}

#[test]
fn each_written_word_has_its_folded_form_at_its_own_number_and_no_place_leaves_the_text() {
    for text in WRITTEN_AS_THEY_STAND {
        assert_placed(text);
    }
}

fn assert_placed(text: &str) {
    let words = thin(written(text).count());
    let mut single = Vec::new();
    for (term, CountedTerm { places, .. }) in &counted_terms(&[text]).into_iter().collect::<BTreeMap<_, _>>() {
        let inside = |place: &WordPlace| place.span > 0 && place.start.saturating_add(place.span) <= words;
        assert!(places.iter().all(inside), "{text:?} {term}");
        single.extend(places.iter().filter(|place| place.span == 1).map(|place| (place.start, term.clone())));
    }
    single.sort_unstable();
    assert_eq!(single, (0..).zip(sequence(text)).collect::<Vec<_>>(), "{text:?}");
}
