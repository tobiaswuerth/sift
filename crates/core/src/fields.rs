use crate::words::folded;

pub const MARK: char = '\u{1}';
const SPLIT: char = '=';
pub(crate) const MOST_FIELDS: usize = 64;
const MOST_VALUE: usize = 200;
const FIELD_NUMBER_MARKS: &str = "+-.e";
pub const DAY_MARK: char = '-';
pub const CLOCK_MARK: char = ':';
const TIME_MARK: char = 't';
const FIELD_LEAST_DATE: usize = 7;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldValue {
    pub name: String,
    pub value: String,
}

#[must_use]
pub fn normalised(value: &str) -> String {
    folded(value).trim().to_owned()
}

#[must_use]
pub fn term(key: &str, value: &str) -> String {
    format!("{MARK}{}{SPLIT}{}", folded(key.trim()), normalised(value))
}

#[must_use]
pub fn prefix(key: &str) -> String {
    format!("{MARK}{}{SPLIT}", folded(key.trim()))
}

pub fn keep(fields: &mut Vec<FieldValue>, key: &str, value: &str) {
    hold_field(fields, key, &unquoted(value));
}

pub(crate) fn hold_field(fields: &mut Vec<FieldValue>, key: &str, value: &str) {
    let named = !key.trim().is_empty() && !key.contains(SPLIT);
    let fits = named && !value.is_empty() && value.len() <= MOST_VALUE;
    if fits && fields.len() < MOST_FIELDS {
        fields.push(FieldValue { name: key.trim().to_owned(), value: value.to_owned() });
    }
}

fn unquoted(value: &str) -> String {
    let value = value.trim();
    let inner = ['"', '\''].iter().find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote));
    inner.unwrap_or(value).to_owned()
}

#[must_use]
pub fn value<'a>(term: &'a str, prefix: &str) -> Option<&'a str> {
    term.strip_prefix(prefix)
}

#[must_use]
pub fn number_like(value: &str) -> bool {
    let written = value.chars().all(|letter| letter.is_ascii_digit() || FIELD_NUMBER_MARKS.contains(letter));
    written && value.parse::<f64>().is_ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateParts<'a> {
    pub day: &'a str,
    pub time: &'a str,
}

#[must_use]
pub fn dated(value: &str) -> Option<DateParts<'_>> {
    let found = match value.split_once(TIME_MARK) {
        Some((_, "")) => return None,
        Some((day, time)) => DateParts { day, time },
        None => DateParts { day: value, time: "" },
    };
    let made_of = |part: &str, mark: char| part.chars().all(|letter| letter.is_ascii_digit() || letter == mark);
    let begun = found.day.starts_with(|letter: char| letter.is_ascii_digit());
    (begun && made_of(found.day, DAY_MARK) && made_of(found.time, CLOCK_MARK)).then_some(found)
}

#[must_use]
pub fn date_like(value: &str) -> bool {
    value.len() >= FIELD_LEAST_DATE && dated(value).is_some()
}
