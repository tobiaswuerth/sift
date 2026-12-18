use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

use crate::num::thin;

#[must_use]
pub fn terms(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in text.unicode_words() {
        let pieces = pieces(word);
        if pieces.len() > 1 {
            found.extend(pieces);
        }
        found.push(folded(word));
    }
    found
}

#[must_use]
pub fn count(text: &str) -> u32 {
    thin(text.unicode_words().count())
}

#[must_use]
pub fn sentences(text: &str) -> Vec<(usize, &str)> {
    text.split_sentence_bound_indices().collect()
}

#[must_use]
pub fn starts(text: &str) -> Vec<usize> {
    text.unicode_word_indices().map(|(start, _)| start).collect()
}

/// The words of a text as written, neither folded nor split.
pub fn written(text: &str) -> impl Iterator<Item = &str> {
    text.unicode_words()
}

#[must_use]
pub fn sequence(text: &str) -> Vec<String> {
    text.unicode_words().map(folded).collect()
}

#[must_use]
pub fn apart(one: &str, other: &str) -> usize {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    let mut before: Vec<usize> = (0..=other.len()).collect();
    let mut earlier: Vec<usize> = before.clone();
    for (place, letter) in one.iter().enumerate() {
        let mut row = vec![place + 1];
        for (column, theirs) in other.iter().enumerate() {
            let replaced = before.get(column).copied().unwrap_or_default() + usize::from(letter != theirs);
            let deleted = before.get(column + 1).copied().unwrap_or_default() + 1;
            let inserted = row.get(column).copied().unwrap_or_default() + 1;
            let mut best = replaced.min(deleted).min(inserted);
            let swapped =
                place > 0 && column > 0 && one.get(place - 1) == Some(theirs) && other.get(column - 1) == Some(letter);
            if swapped {
                best = best.min(earlier.get(column - 1).copied().unwrap_or_default() + 1);
            }
            row.push(best);
        }
        earlier = std::mem::replace(&mut before, row);
    }
    before.last().copied().unwrap_or_default()
}

/// The version of the rules that turn text into terms (folding, splitting, fields as terms). A store records the
/// version its words were indexed by; one indexed by other rules is derived again from its sources.
pub const RULES: u64 = 1;

#[must_use]
/// A word as compared: compatibility forms decomposed (fullwidth letters, ligatures), accents and invisible marks
/// (soft hyphens, zero-width joiners) dropped, case folded as Unicode folds it (`ß` is `ss`, a final `ς` is `σ`).
pub fn folded(word: &str) -> String {
    let shown = |letter: &char| !is_combining_mark(*letter) && !INVISIBLE.contains(letter);
    let mut folded = String::with_capacity(word.len());
    for letter in word.nfkd().filter(shown).flat_map(char::to_lowercase) {
        match letter {
            'ß' => folded.push_str("ss"),
            'ς' => folded.push('σ'),
            other => folded.push(other),
        }
    }
    folded
}

const INVISIBLE: [char; 6] = ['\u{ad}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}'];

/// A text in its composed and its decomposed form, as file names come in either.
#[must_use]
pub fn forms(text: &str) -> [String; 2] {
    [text.nfc().collect(), text.nfd().collect()]
}

fn pieces(word: &str) -> Vec<String> {
    let letters: Vec<char> = word.chars().filter(|letter| !INVISIBLE.contains(letter)).collect();
    let mut pieces = Vec::new();
    let mut piece = String::new();
    for (place, letter) in letters.iter().copied().enumerate() {
        let before = place.checked_sub(1).and_then(|before| letters.get(before)).copied();
        let after = letters.get(place + 1).copied();
        if !joins(letter) || before.is_some_and(|before| parted(before, letter, after)) {
            pieces.push(folded(&piece));
            piece.clear();
        }
        if joins(letter) {
            piece.push(letter);
        }
    }
    pieces.push(folded(&piece));
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

fn joins(letter: char) -> bool {
    letter.is_alphanumeric() || is_combining_mark(letter)
}

fn parted(before: char, here: char, after: Option<char>) -> bool {
    let camel = before.is_lowercase() && here.is_uppercase();
    let acronym = before.is_uppercase() && here.is_uppercase() && after.is_some_and(char::is_lowercase);
    let kind = before.is_alphabetic() != here.is_alphabetic();
    before.is_alphanumeric() && here.is_alphanumeric() && (camel || acronym || kind)
}
