use crate::words::folded;

pub const MARK: char = '\u{1}';
const MOST_FIELDS: usize = 64;
const MOST_VALUE: usize = 200;

/// The term under which a document's field value is indexed: never a word, as no word holds the mark.
#[must_use]
pub fn term(key: &str, value: &str) -> String {
    format!("{MARK}{}={}", folded(key.trim()), folded(value.trim()))
}

/// What every term of one field starts with.
#[must_use]
pub fn prefix(key: &str) -> String {
    format!("{MARK}{}=", folded(key.trim()))
}

/// The fields of Markdown front matter (`---` lines around `key: value`, `key: [a, b]` or `key:` with `- item`
/// lines), one pair for each value; values too long to filter by are left out.
#[must_use]
pub fn front(text: &str) -> Vec<(String, String)> {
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

/// Adds a field if it fits and fewer than the most are kept, so that no document holds more than that many.
pub fn keep(fields: &mut Vec<(String, String)>, key: &str, value: &str) {
    let value = unquoted(value);
    let fits = !key.trim().is_empty() && !value.is_empty() && value.len() <= MOST_VALUE;
    if fits && fields.len() < MOST_FIELDS {
        fields.push((key.trim().to_owned(), value));
    }
}

fn unquoted(value: &str) -> String {
    let value = value.trim();
    let inner = ['"', '\''].iter().find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote));
    inner.unwrap_or(value).to_owned()
}

/// The value of a field term, if the term belongs to that field's prefix.
#[must_use]
pub fn value<'a>(term: &'a str, prefix: &str) -> Option<&'a str> {
    term.strip_prefix(prefix)
}
