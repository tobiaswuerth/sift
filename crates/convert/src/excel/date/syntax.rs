use super::super::code;
use super::{DateToken, ElapsedUnit, MeridiemStyle};

struct ElapsedPart {
    unit: ElapsedUnit,
    count: usize,
}

#[derive(Clone, Copy)]
enum DateField {
    Year,
    Month,
    Day,
    Hour,
    Second,
}

pub(super) fn tokens(code_text: &str) -> Vec<DateToken> {
    let chars = code::chars(code_text);
    let mut found = Vec::new();
    let mut cursor = 0_usize;
    while let Some(letter) = code::at(&chars, cursor) {
        cursor = next_token(&chars, cursor, letter, &mut found);
    }
    found
}

fn next_token(chars: &[char], index: usize, letter: char, found: &mut Vec<DateToken>) -> usize {
    match letter {
        '"' | '\\' => quoted_token(chars, index, letter, found),
        '_' | '*' => skipped_token(chars, index, letter, found),
        '[' => bracket_token(chars, index, found),
        '.' => fraction_token(chars, index, found).unwrap_or_else(|| literal(index, ".", found)),
        'A' | 'a' => meridiem_token(chars, index, found).unwrap_or_else(|| literal(index, &letter.to_string(), found)),
        'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
            letters_token(chars, index, letter, field(letter), found)
        }
        other => literal(index, &other.to_string(), found),
    }
}

fn quoted_token(chars: &[char], index: usize, letter: char, found: &mut Vec<DateToken>) -> usize {
    let scanned = code::text_literal(chars, index, letter);
    found.push(DateToken::Text(scanned.text));
    scanned.next
}

fn skipped_token(chars: &[char], index: usize, letter: char, found: &mut Vec<DateToken>) -> usize {
    if letter == '_' {
        found.push(DateToken::Text(" ".to_owned()));
    }
    code::skip_one(chars, index)
}

fn literal(index: usize, text: &str, found: &mut Vec<DateToken>) -> usize {
    found.push(DateToken::Text(text.to_owned()));
    index.saturating_add(1)
}

const fn field(letter: char) -> DateField {
    match letter.to_ascii_lowercase() {
        'y' => DateField::Year,
        'm' => DateField::Month,
        'd' => DateField::Day,
        'h' => DateField::Hour,
        _ => DateField::Second,
    }
}

fn letters_token(chars: &[char], index: usize, letter: char, kind: DateField, found: &mut Vec<DateToken>) -> usize {
    let mut next = index.saturating_add(1);
    while code::at(chars, next).is_some_and(|other| other.eq_ignore_ascii_case(&letter)) {
        next = next.saturating_add(1);
    }
    let count = next.saturating_sub(index);
    let token = match kind {
        DateField::Year => DateToken::Year(count),
        DateField::Month => DateToken::Month(count),
        DateField::Day => DateToken::Day(count),
        DateField::Hour => DateToken::Hour(count),
        DateField::Second => DateToken::Second(count),
    };
    found.push(token);
    next
}

fn meridiem_token(chars: &[char], index: usize, found: &mut Vec<DateToken>) -> Option<usize> {
    let lower = code::at(chars, index).is_some_and(char::is_lowercase);
    if code::prefixed(chars, index, "am/pm") {
        found.push(DateToken::Meridiem(MeridiemStyle { lower, short: false }));
        return Some(index.saturating_add(5));
    }
    if code::prefixed(chars, index, "a/p") {
        found.push(DateToken::Meridiem(MeridiemStyle { lower, short: true }));
        return Some(index.saturating_add(3));
    }
    None
}

fn bracket_token(chars: &[char], index: usize, found: &mut Vec<DateToken>) -> usize {
    let scanned = code::bracketed(chars, index);
    if let Some(part) = elapsed_part(&scanned.text) {
        found.push(DateToken::Elapsed { unit: part.unit, count: part.count });
        return scanned.next;
    }
    if let Some(symbol) = code::currency(&scanned.text) {
        found.push(DateToken::Text(symbol.to_owned()));
    }
    scanned.next
}

fn elapsed_part(content: &str) -> Option<ElapsedPart> {
    let lowered = content.to_ascii_lowercase();
    let mut letters = lowered.chars();
    let first = letters.next()?;
    let unit = match first {
        'h' => ElapsedUnit::Hour,
        'm' => ElapsedUnit::Minute,
        's' => ElapsedUnit::Second,
        _ => return None,
    };
    if !letters.all(|letter| letter == first) {
        return None;
    }
    Some(ElapsedPart { unit, count: content.len() })
}

fn fraction_token(chars: &[char], index: usize, found: &mut Vec<DateToken>) -> Option<usize> {
    if !matches!(found.last(), Some(DateToken::Second(_))) {
        return None;
    }
    let mut next = index.saturating_add(1);
    while code::at(chars, next) == Some('0') {
        next = next.saturating_add(1);
    }
    let count = next.saturating_sub(index).saturating_sub(1).min(super::MOST_FRACTION_DIGITS);
    if count == 0 {
        return None;
    }
    found.push(DateToken::Fraction(count));
    Some(next)
}
