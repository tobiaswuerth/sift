use crate::grid::reference::{LAST_COLUMN, LAST_ROW, Spot};

const COLUMN_LETTERS: u32 = 26;
const ALPHANUMERIC: u32 = 36;
const MOST_COLUMN_LETTERS: usize = 3;
const MOST_FIGURES: usize = 7;
pub(super) const RADIX: u32 = 10;

pub(super) fn spot(text: &str) -> Option<Spot> {
    let trimmed = text.trim();
    let split = trimmed.find(|letter: char| !letter.is_ascii_alphabetic()).unwrap_or(trimmed.len());
    let (letters, figures) = trimmed.split_at_checked(split)?;
    Some(Spot { row: row(figures)?, column: lettered(letters)? })
}

pub(super) fn row(text: &str) -> Option<u32> {
    number(text).filter(|row| (1..=LAST_ROW).contains(row))
}

pub(super) fn column(text: &str) -> Option<u32> {
    number(text).filter(|column| (1..=LAST_COLUMN).contains(column))
}

pub(super) fn number(text: &str) -> Option<u32> {
    let figures = text.trim();
    if figures.is_empty() || figures.len() > MOST_FIGURES {
        return None;
    }
    figures.chars().try_fold(0_u32, |value, figure| value.checked_mul(RADIX)?.checked_add(figure.to_digit(RADIX)?))
}

fn lettered(letters: &str) -> Option<u32> {
    if letters.is_empty() || letters.len() > MOST_COLUMN_LETTERS {
        return None;
    }
    let value = letters.chars().try_fold(0_u32, |value, letter| {
        let place = letter.to_digit(ALPHANUMERIC)?.checked_sub(RADIX.saturating_sub(1))?;
        value.checked_mul(COLUMN_LETTERS)?.checked_add(place)
    })?;
    (value <= LAST_COLUMN).then_some(value)
}
