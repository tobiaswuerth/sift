use std::ops::RangeInclusive;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

use crate::num::thin;

const HYPHENS: [char; 2] = ['-', '\u{2010}'];
const SOFT: char = '\u{ad}';
pub const MOST_REPEATED: usize = 100;

struct Fragment<'a> {
    text: &'a str,
    continues: bool,
}

fn fragments(text: &str) -> impl Iterator<Item = Fragment<'_>> {
    let (mut before, mut end) = ("", 0);
    text.unicode_word_indices().map(move |(start, word)| {
        let gap = text.get(end..start).unwrap_or_default();
        let continues = broken(before, gap) && word.starts_with(char::is_lowercase);
        (before, end) = (word, start.saturating_add(word.len()));
        Fragment { text: word, continues }
    })
}

fn broken(before: &str, gap: &str) -> bool {
    let rest = if before.ends_with(SOFT) { Some(gap) } else { gap.strip_prefix(HYPHENS) };
    let ended = rest.is_some_and(|rest| matches!(rest.trim_matches([' ', '\t']), "\n" | "\r\n"));
    ended && before.trim_end_matches(SOFT).ends_with(char::is_lowercase)
}

#[must_use]
pub fn terms(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut whole = String::new();
    for word in fragments(text) {
        let pieces = pieces(word.text);
        if pieces.len() > 1 {
            found.extend(pieces);
        }
        let plain = folded(word.text);
        found.push(plain.clone());
        if word.continues {
            whole.push_str(&plain);
            found.push(whole.clone());
        } else {
            whole = plain;
        }
    }
    found
}

#[must_use]
pub fn unbroken(text: &str) -> Option<Vec<String>> {
    let mut whole: Vec<String> = Vec::new();
    let mut joined = false;
    for word in fragments(text) {
        let plain = folded(word.text);
        if let Some(last) = whole.last_mut().filter(|_| word.continues) {
            last.push_str(&plain);
            joined = true;
        } else {
            whole.push(plain);
        }
    }
    joined.then_some(whole)
}

#[must_use]
pub fn count(text: &str) -> u32 {
    thin(text.unicode_words().count())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sentence<'a> {
    pub offset: usize,
    pub text: &'a str,
}

#[must_use]
pub fn sentences(text: &str) -> Vec<Sentence<'_>> {
    text.split_sentence_bound_indices().map(|(offset, text)| Sentence { offset, text }).collect()
}

#[must_use]
pub fn starts(text: &str) -> Vec<usize> {
    text.unicode_word_indices().map(|(start, _)| start).collect()
}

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
        let mut row = vec![place.saturating_add(1)];
        for (column, theirs) in other.iter().enumerate() {
            let replaced = cell(&before, column).saturating_add(usize::from(letter != theirs));
            let deleted = cell(&before, column.saturating_add(1)).saturating_add(1);
            let inserted = cell(&row, column).saturating_add(1);
            let best = replaced.min(deleted).min(inserted);
            let swapped = place.checked_sub(1).zip(column.checked_sub(1)).and_then(|(above, left)| {
                (one.get(above) == Some(theirs) && other.get(left) == Some(letter))
                    .then_some(cell(&earlier, left).saturating_add(1))
            });
            row.push(swapped.map_or(best, |swap| best.min(swap)));
        }
        earlier = std::mem::replace(&mut before, row);
    }
    before.last().copied().unwrap_or_default()
}

fn cell(row: &[usize], column: usize) -> usize {
    row.get(column).copied().unwrap_or_default()
}

const ACCENTS: [RangeInclusive<char>; 11] = [
    '\u{300}'..='\u{36f}',
    '\u{483}'..='\u{489}',
    '\u{591}'..='\u{5c7}',
    '\u{610}'..='\u{6ed}',
    '\u{897}'..='\u{8ff}',
    '\u{1ab0}'..='\u{1aff}',
    '\u{1dc0}'..='\u{1dff}',
    '\u{20d0}'..='\u{20ff}',
    '\u{fb1e}'..='\u{fb1e}',
    '\u{fe20}'..='\u{fe2f}',
    '\u{10efc}'..='\u{10eff}',
];

#[derive(PartialEq, Eq)]
struct MarkedLetter {
    letter: char,
    mark: char,
}

const OWN_LETTERS: [MarkedLetter; 3] = [
    MarkedLetter { letter: 'и', mark: '\u{306}' },
    MarkedLetter { letter: 'у', mark: '\u{306}' },
    MarkedLetter { letter: 'і', mark: '\u{308}' },
];

fn accent(letter: char) -> bool {
    is_combining_mark(letter) && ACCENTS.iter().any(|range| range.contains(&letter))
}

#[must_use]
pub fn folded(word: &str) -> String {
    let mut folded = String::with_capacity(word.len());
    let mut base = None;
    for letter in word.nfkd().filter(|letter| !ignorable(*letter)).flat_map(char::to_lowercase) {
        if accent(letter) {
            let marked = base.map(|base| MarkedLetter { letter: base, mark: letter });
            if marked.is_some_and(|marked| OWN_LETTERS.contains(&marked)) {
                folded.push(letter);
            }
            continue;
        }
        base = Some(letter);
        match letter {
            'ß' => folded.push_str("ss"),
            'ς' => folded.push('σ'),
            other => folded.push(other),
        }
    }
    folded
}

const IGNORABLE: [RangeInclusive<char>; 17] = [
    '\u{ad}'..='\u{ad}',
    '\u{34f}'..='\u{34f}',
    '\u{61c}'..='\u{61c}',
    '\u{115f}'..='\u{1160}',
    '\u{17b4}'..='\u{17b5}',
    '\u{180b}'..='\u{180f}',
    '\u{200b}'..='\u{200f}',
    '\u{202a}'..='\u{202e}',
    '\u{2060}'..='\u{206f}',
    '\u{3164}'..='\u{3164}',
    '\u{fe00}'..='\u{fe0f}',
    '\u{feff}'..='\u{feff}',
    '\u{ffa0}'..='\u{ffa0}',
    '\u{fff0}'..='\u{fff8}',
    '\u{1bca0}'..='\u{1bca3}',
    '\u{1d173}'..='\u{1d17a}',
    '\u{e0000}'..='\u{e0fff}',
];

pub(crate) fn ignorable(letter: char) -> bool {
    IGNORABLE.iter().any(|range| range.contains(&letter))
}

#[must_use]
pub fn forms(text: &str) -> [String; 2] {
    [text.nfc().collect(), text.nfd().collect()]
}

fn pieces(word: &str) -> Vec<String> {
    let letters: Vec<char> = word.chars().filter(|letter| !ignorable(*letter)).collect();
    let mut pieces = Vec::new();
    let mut piece = String::new();
    for (place, letter) in letters.iter().copied().enumerate() {
        if !joins(letter) || begins(&letters, place, letter) {
            pieces.push(folded(&piece));
            piece.clear();
        }
        if joins(letter) {
            piece.push(letter);
        }
    }
    pieces.push(folded(&piece));
    pieces.retain(|found| !found.is_empty());
    pieces
}

fn begins(letters: &[char], place: usize, letter: char) -> bool {
    if is_combining_mark(letter) {
        return false;
    }
    let before = letters.get(..place).unwrap_or_default().iter().rev();
    let after = letters.iter().skip(place).skip(1);
    unmarked(before).is_some_and(|before| parted(before, letter, unmarked(after)))
}

fn unmarked<'a>(mut letters: impl Iterator<Item = &'a char>) -> Option<char> {
    letters.find(|letter| !is_combining_mark(**letter)).copied()
}

pub(crate) fn base_letters(word: &str) -> impl Iterator<Item = char> {
    word.chars().filter(|letter| !is_combining_mark(*letter))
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

#[must_use]
pub fn clipped(text: &str, most: usize) -> String {
    let kept = text.get(..text.floor_char_boundary(most)).unwrap_or_default();
    if kept.len() == text.len() { text.to_owned() } else { format!("{kept}\u{2026}") }
}
