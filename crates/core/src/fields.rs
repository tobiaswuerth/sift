use crate::words::folded;

pub const MARK: char = '\u{1}';
const SPLIT: char = '=';
const MOST_FIELDS: usize = 64;
const MOST_VALUE: usize = 200;
const FIELD_NUMBER_MARKS: &str = "+-.e";
const FIELD_DATE_MARKS: &str = "-:t";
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

#[must_use]
pub fn front(text: &str) -> Vec<FieldValue> {
    let mut lines = text.strip_prefix('\u{feff}').unwrap_or(text).lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Vec::new();
    }
    let mut fields = Vec::new();
    let mut listing: Option<String> = None;
    let mut closed = false;
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            closed = true;
            break;
        }
        if let (Some(key), Some(item)) = (&listing, line.trim_start().strip_prefix("- ")) {
            keep(&mut fields, key, item);
            continue;
        }
        listing = None;
        let Some((key, value)) = line.split_once(':').filter(|(key, _)| !key.starts_with([' ', '\t', '#'])) else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match value.strip_prefix('[').and_then(|listed| listed.strip_suffix(']')) {
            Some(listed) => listed.split(',').take(MOST_FIELDS).for_each(|item| keep(&mut fields, key, item)),
            None if value.is_empty() => listing = Some(key.to_owned()),
            None => keep(&mut fields, key, value),
        }
    }
    if closed { fields } else { Vec::new() }
}

pub fn keep(fields: &mut Vec<FieldValue>, key: &str, value: &str) {
    let value = unquoted(value);
    let named = !key.trim().is_empty() && !key.contains(SPLIT);
    let fits = named && !value.is_empty() && value.len() <= MOST_VALUE;
    if fits && fields.len() < MOST_FIELDS {
        fields.push(FieldValue { name: key.trim().to_owned(), value });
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

#[must_use]
pub fn date_like(value: &str) -> bool {
    value.len() >= FIELD_LEAST_DATE
        && value.chars().all(|letter| letter.is_ascii_digit() || FIELD_DATE_MARKS.contains(letter))
}
