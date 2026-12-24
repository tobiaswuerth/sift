use std::fmt;

const UNMEASURED: &str = "a line is cut at the size";
const BEFORE_NUMBER: &str = "line ";
const LINE_HOLDS: &str = " is cut at the size: the line holds ";
const OUTLINE_HOLDS: &str = " is cut at the size: its entries in the outline hold ";
const AFTER_BYTES: &str = " bytes";
const MOST_DIGITS: usize = 20;

#[derive(Clone, Copy)]
pub(crate) enum CutText {
    Line,
    Outline,
}

pub(crate) struct CutLine {
    pub(crate) number: u32,
    pub(crate) held: usize,
    pub(crate) of: CutText,
}

impl fmt::Display for CutLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let holds = match self.of {
            CutText::Line => LINE_HOLDS,
            CutText::Outline => OUTLINE_HOLDS,
        };
        write!(f, "{BEFORE_NUMBER}{}{holds}{}{AFTER_BYTES}", self.number, self.held)
    }
}

fn counted(digits: &str) -> bool {
    (1..=MOST_DIGITS).contains(&digits.len()) && digits.bytes().all(|digit| digit.is_ascii_digit())
}

fn measured(note: &str) -> bool {
    let inner = note.strip_prefix(BEFORE_NUMBER).and_then(|rest| rest.strip_suffix(AFTER_BYTES));
    let counts = |holds: &str| inner.and_then(|inner| inner.split_once(holds));
    let measured = |(number, held): (&str, &str)| counted(number) && counted(held);
    [LINE_HOLDS, OUTLINE_HOLDS].into_iter().filter_map(counts).any(measured)
}

#[must_use]
pub fn cut_noted(note: &str) -> &str {
    if measured(note) { note } else { UNMEASURED }
}
