mod matter;

use std::fmt;

use crate::words::folded;

use self::matter::read;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    Syntax(String),
    Anchors,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(cause) => write!(shown, "its front matter is not YAML: {cause}"),
            Self::Anchors => shown.write_str("its front matter expands anchors beyond the limit"),
        }
    }
}

impl std::error::Error for Unreadable {}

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
    front_matter(text).unwrap_or_default()
}

pub fn front_matter(text: &str) -> Result<Vec<FieldValue>, Unreadable> {
    let Some(body) = fenced(text) else {
        return Ok(Vec::new());
    };
    read(&body)
}

fn fenced(text: &str) -> Option<String> {
    let mut lines = text.strip_prefix('\u{feff}').unwrap_or(text).lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return None;
    }
    let mut body = String::new();
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            return Some(body);
        }
        body.push_str(line);
        body.push('\n');
    }
    None
}

pub fn keep(fields: &mut Vec<FieldValue>, key: &str, value: &str) {
    hold_field(fields, key, &unquoted(value));
}

pub(super) fn hold_field(fields: &mut Vec<FieldValue>, key: &str, value: &str) {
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

#[must_use]
pub fn date_like(value: &str) -> bool {
    value.len() >= FIELD_LEAST_DATE
        && value.chars().all(|letter| letter.is_ascii_digit() || FIELD_DATE_MARKS.contains(letter))
}
