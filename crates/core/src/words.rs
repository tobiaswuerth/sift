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

fn folded(word: &str) -> String {
    word.nfd().filter(|letter| !is_combining_mark(*letter)).flat_map(char::to_lowercase).collect()
}

fn pieces(word: &str) -> Vec<String> {
    let letters: Vec<char> = word.chars().collect();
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
