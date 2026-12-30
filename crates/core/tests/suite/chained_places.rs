use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use sift_core::counted_terms::{CountedTerm, counted_terms};
use sift_core::num::thin;
use sift_core::words::{level, sequence, unbroken, written};
use sift_testkit::seeded::Seeded;

const ROUNDS: usize = 400;
const MOST_WORDS: u64 = 24;
const LONGEST_RUN: usize = 3;
const FEWEST_RUNS: usize = 10_000;

fn drawn_word(seeded: &mut Seeded) -> String {
    let (word, other) = (seeded.word(), seeded.word());
    let (head, tail) = word.split_at(2);
    match seeded.below(12) {
        0 => format!("{head}-\n{tail}"),
        1 => format!("{word}\u{2082}{other}"),
        2 => format!("{word}\u{b2}"),
        3 => "H\u{2082}O\u{2082}".to_owned(),
        4 => "o2 h2".to_owned(),
        5 => format!("{word}2"),
        6 => format!("{word} {word}"),
        7 => format!("{head}\u{ad}\n{tail}-{other}"),
        8 => format!("{word}\u{2082}{head}-\n{tail}"),
        9 => "\u{b9}\u{b2}".to_owned(),
        _ => word.to_owned(),
    }
}

fn drawn_text(seeded: &mut Seeded) -> String {
    let words: Vec<String> = (0..seeded.below(MOST_WORDS)).map(|_| drawn_word(seeded)).collect();
    words.iter().fold(String::new(), |text, word| {
        let gap = if seeded.below(6) == 0 { "\n" } else { " " };
        format!("{text}{word}{gap}")
    })
}

fn spellings(text: &str) -> Vec<Vec<String>> {
    std::iter::once(sequence(text)).chain(unbroken(text)).chain(level(text)).collect()
}

fn assert_chained(counted: &HashMap<String, CountedTerm>, run: &[String], within: &Range<u32>) {
    let mut ends: Option<BTreeSet<u32>> = None;
    for word in run {
        let stood = counted.get(word).into_iter().flat_map(|term| &term.places);
        let follows = stood.filter(|place| {
            within.contains(&place.start) && ends.as_ref().is_none_or(|ends| ends.contains(&place.start))
        });
        ends = Some(
            follows.map(|place| place.start.saturating_add(place.span)).filter(|end| *end <= within.end).collect(),
        );
    }
    assert!(ends.is_some_and(|ends| !ends.is_empty()), "{run:?} does not chain within {within:?}: {counted:?}");
}

fn assert_runs_chained(counted: &HashMap<String, CountedTerm>, part: &str, within: &Range<u32>) -> usize {
    let mut checked = 0_usize;
    for spelling in spellings(part) {
        for length in 2..=LONGEST_RUN {
            for run in spelling.windows(length) {
                assert_chained(counted, run, within);
                checked = checked.saturating_add(1);
            }
        }
    }
    checked
}

#[test]
fn neighbouring_words_of_a_spelling_have_places_that_chain_within_their_part() {
    let mut seeded = Seeded::new(41);
    let mut checked = 0_usize;
    for _ in 0..ROUNDS {
        let (text, headings) = (drawn_text(&mut seeded), drawn_text(&mut seeded));
        let counted = counted_terms(&[&text, &headings]);
        let gap = thin(written(&text).count());
        let first = gap.saturating_add(1);
        let behind = first..first.saturating_add(thin(written(&headings).count()));
        checked = checked.saturating_add(assert_runs_chained(&counted, &text, &(0..gap)));
        checked = checked.saturating_add(assert_runs_chained(&counted, &headings, &behind));
        let covering = |place: &sift_core::word_places::WordPlace| {
            let end = place.start.saturating_add(place.span);
            end <= gap || (behind.start <= place.start && end <= behind.end)
        };
        assert!(counted.values().all(|term| term.places.iter().all(covering)), "{text:?} under {headings:?}");
    }
    assert!(checked > FEWEST_RUNS, "only {checked} runs were checked");
}
