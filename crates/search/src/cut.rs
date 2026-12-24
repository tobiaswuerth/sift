use std::fmt;

const UNMEASURED: &str = "a line is cut at the size";
const BEFORE_NUMBER: &str = "line ";
const BEFORE_BYTES: &str = " is cut at the size: the line holds ";
const AFTER_BYTES: &str = " bytes";
const MOST_DIGITS: usize = 20;

pub(crate) struct CutLine {
    pub(crate) number: u32,
    pub(crate) held: usize,
}

impl fmt::Display for CutLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{BEFORE_NUMBER}{}{BEFORE_BYTES}{}{AFTER_BYTES}", self.number, self.held)
    }
}

fn counted(digits: &str) -> bool {
    (1..=MOST_DIGITS).contains(&digits.len()) && digits.bytes().all(|digit| digit.is_ascii_digit())
}

fn measured(note: &str) -> bool {
    let inner = note.strip_prefix(BEFORE_NUMBER).and_then(|rest| rest.strip_suffix(AFTER_BYTES));
    let counts = inner.and_then(|inner| inner.split_once(BEFORE_BYTES));
    counts.is_some_and(|(number, held)| counted(number) && counted(held))
}

#[must_use]
pub fn cut_noted(note: &str) -> &str {
    if measured(note) { note } else { UNMEASURED }
}
