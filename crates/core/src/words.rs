use std::ops::RangeInclusive;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

use crate::num::thin;
use crate::word_places::{PlacedForm, PlacedTerm, WordPlace};

const HYPHENS: [char; 2] = ['-', '\u{2010}'];
const SOFT: char = '\u{ad}';
const NARROW_SPACE: char = '\u{202f}';
pub(crate) const APOSTROPHE: char = '\'';
const APOSTROPHES: [char; 4] = ['\u{2018}', '\u{2019}', '\u{2bb}', '\u{2bc}'];
const SPACED_MARKS: [char; 15] = [
    '\u{37a}', '\u{fc5e}', '\u{fc5f}', '\u{fc60}', '\u{fc61}', '\u{fc62}', '\u{fc63}', '\u{fe70}', '\u{fe72}',
    '\u{fe74}', '\u{fe76}', '\u{fe78}', '\u{fe7a}', '\u{fe7c}', '\u{fe7e}',
];
const MOST_JOINED: usize = 8;
const MOST_GLUED: usize = 32;
pub const MOST_REPEATED: usize = 100;

struct WordCut<'a> {
    start: usize,
    text: &'a str,
}

fn cuts(text: &str) -> impl Iterator<Item = WordCut<'_>> {
    text.unicode_word_indices()
        .flat_map(|(start, joined)| parted(start, joined))
        .filter(|word| word.text.chars().any(spoken))
}

fn parted(mut start: usize, joined: &str) -> impl Iterator<Item = WordCut<'_>> {
    joined.split(NARROW_SPACE).map(move |text| {
        let word = WordCut { start, text };
        start = start.saturating_add(text.len()).saturating_add(NARROW_SPACE.len_utf8());
        word
    })
}

fn spoken(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || (!letter.is_ascii() && letter.is_alphanumeric() && !silent(letter))
}

fn silent(letter: char) -> bool {
    APOSTROPHES.contains(&letter) || SPACED_MARKS.contains(&letter) || accent(letter) || ignorable(letter)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Glued {
    Digit,
    Letters,
}

pub(crate) struct Fragment<'a> {
    text: &'a str,
    number: u32,
    continues: bool,
    glued: Option<Glued>,
}

impl Fragment<'_> {
    fn plain(&self) -> PlacedForm {
        PlacedForm { form: word_folded(self.text), place: WordPlace { start: self.number, span: 1 } }
    }
}

pub(crate) fn fragments(text: &str) -> Vec<Fragment<'_>> {
    let (mut before, mut end, mut joined, mut chain) = ("", 0, 1_usize, 1_usize);
    let numbered = (0_u32..).zip(cuts(text)).map(|(number, WordCut { start, text: word })| {
        let gap = text.get(end..start).unwrap_or_default();
        let continues = joined < MOST_JOINED && broken(before, gap) && word.starts_with(char::is_lowercase);
        joined = if continues { joined.saturating_add(1) } else { 1 };
        let glued = if gap.is_empty() && chain < MOST_GLUED { glue(before, word, chain) } else { None };
        chain = if glued.is_some() { chain.saturating_add(1) } else { 1 };
        (before, end) = (word, start.saturating_add(word.len()));
        Fragment { text: word, number, continues, glued }
    });
    numbered.collect()
}

const fn off_line(letter: char) -> bool {
    matches!(letter, '\u{b2}' | '\u{b3}' | '\u{b9}' | '\u{2070}' | '\u{2074}'..='\u{2079}' | '\u{2080}'..='\u{2089}')
}

fn glue(before: &str, word: &str, chain: usize) -> Option<Glued> {
    let digit = word.starts_with(off_line);
    let after_digit = chain > 1 && before.ends_with(off_line);
    let after_letter = base_letters(before).last().is_some_and(char::is_alphabetic);
    if digit && (after_digit || after_letter) {
        Some(Glued::Digit)
    } else {
        (after_digit && word.starts_with(char::is_alphabetic)).then_some(Glued::Letters)
    }
}

fn broken(before: &str, gap: &str) -> bool {
    let rest = if before.ends_with(SOFT) { Some(gap) } else { gap.strip_prefix(HYPHENS) };
    let ended = rest.is_some_and(|rest| matches!(rest.trim_matches([' ', '\t']), "\n" | "\r\n"));
    ended && before.trim_end_matches(SOFT).ends_with(char::is_lowercase)
}

#[must_use]
pub fn terms(text: &str) -> Vec<String> {
    placed_terms(&fragments(text)).into_iter().map(|term| term.text).collect()
}

pub(crate) fn placed_terms(words: &[Fragment<'_>]) -> Vec<PlacedTerm> {
    let mut found = Vec::new();
    let (mut whole, mut level) = (PlacedForm::default(), PlacedForm::default());
    for word in words {
        let plain = word.plain();
        found.extend(pieces(word.text).into_iter().filter(|piece| *piece != plain.form).map(PlacedTerm::piece));
        found.push(PlacedTerm::from(&plain));
        if word.continues {
            whole.join(&plain);
            found.push(PlacedTerm::from(&whole));
        } else {
            whole.begin(&plain);
        }
        if word.glued.is_some() {
            level.join(&plain);
            found.push(PlacedTerm::from(&level));
        } else {
            level.begin(&whole);
        }
    }
    found
}

fn joined(words: &[Fragment<'_>], joins: impl Fn(&Fragment<'_>) -> bool) -> Vec<PlacedForm> {
    let mut whole: Vec<PlacedForm> = Vec::new();
    for word in words {
        let plain = word.plain();
        match whole.last_mut().filter(|_| joins(word)) {
            Some(last) => last.join(&plain),
            None => whole.push(plain),
        }
    }
    whole
}

fn spelled(forms: Vec<PlacedForm>) -> Vec<String> {
    forms.into_iter().map(|placed| placed.form).collect()
}

#[must_use]
pub fn unbroken(text: &str) -> Option<Vec<String>> {
    placed_unbroken(&fragments(text)).map(spelled)
}

pub(crate) fn placed_unbroken(words: &[Fragment<'_>]) -> Option<Vec<PlacedForm>> {
    let broken = |word: &Fragment<'_>| word.continues;
    words.iter().any(broken).then(|| joined(words, broken))
}

#[must_use]
pub fn level(text: &str) -> Vec<Vec<String>> {
    placed_level(&fragments(text)).into_iter().map(spelled).collect()
}

pub(crate) fn placed_level(words: &[Fragment<'_>]) -> Vec<Vec<PlacedForm>> {
    if words.iter().all(|word| word.glued.is_none()) {
        return Vec::new();
    }
    let digits = joined(words, |word| word.continues || word.glued == Some(Glued::Digit));
    vec![digits, joined(words, |word| word.continues || word.glued.is_some())]
}

#[must_use]
pub fn count(text: &str) -> u32 {
    thin(cuts(text).count())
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
    cuts(text).map(|word| word.start).collect()
}

pub fn written(text: &str) -> impl Iterator<Item = &str> {
    cuts(text).map(|word| word.text)
}

#[must_use]
pub(crate) fn last_end(text: &str, most: usize) -> Option<usize> {
    let ends = cuts(text).map(|word| word.start.saturating_add(word.text.len()));
    ends.take_while(|end| *end <= most).last()
}

#[must_use]
pub fn sequence(text: &str) -> Vec<String> {
    written(text).map(word_folded).collect()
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
            mark if APOSTROPHES.contains(&mark) => folded.push(APOSTROPHE),
            other => folded.push(other),
        }
    }
    folded
}

pub(crate) fn word_folded(word: &str) -> String {
    let mut plain = folded(word);
    plain.retain(|letter| !letter.is_whitespace());
    if plain.starts_with(APOSTROPHE) || plain.ends_with(APOSTROPHE) {
        return plain.trim_matches(APOSTROPHE).to_owned();
    }
    plain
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

pub(crate) fn seen(text: &str) -> String {
    text.chars().filter(|letter| !ignorable(*letter)).collect()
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
            pieces.push(word_folded(&piece));
            piece.clear();
        }
        if joins(letter) {
            piece.push(letter);
        }
    }
    pieces.push(word_folded(&piece));
    pieces.retain(|found| !found.is_empty());
    pieces
}

fn begins(letters: &[char], place: usize, letter: char) -> bool {
    if is_combining_mark(letter) {
        return false;
    }
    let before = letters.get(..place).unwrap_or_default().iter().rev();
    let after = letters.iter().skip(place).skip(1);
    unmarked(before).is_some_and(|before| turns(before, letter, unmarked(after)))
}

fn unmarked<'a>(mut letters: impl Iterator<Item = &'a char>) -> Option<char> {
    letters.find(|letter| !is_combining_mark(**letter)).copied()
}

pub(crate) fn base_letters(word: &str) -> impl Iterator<Item = char> {
    word.chars().filter(|letter| !is_combining_mark(*letter))
}

fn joins(letter: char) -> bool {
    (letter.is_alphanumeric() && !APOSTROPHES.contains(&letter)) || is_combining_mark(letter)
}

fn turns(before: char, here: char, after: Option<char>) -> bool {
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
