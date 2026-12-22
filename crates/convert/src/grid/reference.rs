use std::fmt;

const LETTERS: u32 = 26;
const MOST_COLUMN_LETTERS: usize = 3;
const MOST_FIGURES: usize = 7;
pub(crate) const RADIX: u32 = 10;
pub(crate) const LAST_ROW: u32 = 1 << 20;
pub(crate) const LAST_COLUMN: u32 = 1 << 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Spot {
    pub(crate) row: u32,
    pub(crate) column: u32,
}

impl fmt::Display for Spot {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut letters = Vec::new();
        let mut rest = self.column;
        while let Some(below) = rest.checked_sub(1) {
            letters.push(char::from_digit(below.checked_rem(LETTERS).unwrap_or(0).saturating_add(RADIX), 36));
            rest = below.checked_div(LETTERS).unwrap_or(0);
        }
        let named: String = letters.into_iter().rev().flatten().collect();
        write!(shown, "{}{}", named.to_ascii_uppercase(), self.row)
    }
}

pub(crate) fn spot(text: &str) -> Option<Spot> {
    let trimmed = text.trim();
    let split = trimmed.find(|letter: char| !letter.is_ascii_alphabetic()).unwrap_or(trimmed.len());
    let (letters, figures) = trimmed.split_at_checked(split)?;
    Some(Spot { row: row(figures)?, column: lettered(letters)? })
}

pub(crate) fn row(text: &str) -> Option<u32> {
    number(text).filter(|row| (1..=LAST_ROW).contains(row))
}

pub(crate) fn column(text: &str) -> Option<u32> {
    number(text).filter(|column| (1..=LAST_COLUMN).contains(column))
}

pub(crate) fn number(text: &str) -> Option<u32> {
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
        let place = letter.to_digit(36)?.checked_sub(RADIX.saturating_sub(1))?;
        value.checked_mul(LETTERS)?.checked_add(place)
    })?;
    (value <= LAST_COLUMN).then_some(value)
}
