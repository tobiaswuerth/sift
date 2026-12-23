use std::fmt;

const LETTERS: u32 = 26;
const LETTER_BASE: u32 = 36;
const LETTER_A: u32 = 10;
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
            letters
                .push(char::from_digit(below.checked_rem(LETTERS).unwrap_or(0).saturating_add(LETTER_A), LETTER_BASE));
            rest = below.checked_div(LETTERS).unwrap_or(0);
        }
        let named: String = letters.into_iter().rev().flatten().collect();
        write!(shown, "{}{}", named.to_ascii_uppercase(), self.row)
    }
}
