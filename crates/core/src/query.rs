use std::fmt;

use crate::words::{folded, sequence, terms, written};

pub const MOST_TERMS: usize = 64;
const LEAST_PREFIX: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub wanted: Vec<String>,
    pub unwanted: Vec<String>,
    pub phrases: Vec<Vec<String>>,
    pub prefixes: Vec<String>,
    pub said: Vec<String>,
    /// The query as written without its operators, for the meaning side.
    pub plain: String,
    /// Whether the words are those of the query's beginning only, as it held more than `MOST_TERMS`.
    pub cut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    Unclosed,
    Left(String),
    Short(String),
    Long(usize),
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("the query holds no word to search for: give at least one word"),
            Self::Unclosed => formatter.write_str("a quote is not closed: close it, or leave it out"),
            Self::Left(what) => write!(formatter, "`{what}` cannot be left out: only single words can, as -word"),
            Self::Short(prefix) => {
                write!(formatter, "`{prefix}` is too short a prefix: give at least {LEAST_PREFIX} letters before the *")
            }
            Self::Long(count) => write!(formatter, "the query holds {count} words: keep it to {MOST_TERMS}"),
        }
    }
}

impl std::error::Error for Refused {}

/// The query of `text`. A query of more than `MOST_TERMS` words, as a pasted paragraph, is searched by words for its
/// longest beginning that holds no more; the meaning side reads it whole.
pub fn parsed(text: &str) -> Result<Query, Refused> {
    let query = read(text)?;
    if counted(&query) <= MOST_TERMS {
        return Ok(query);
    }
    let mut kept = None;
    for end in text.char_indices().filter(|(_, letter)| letter.is_whitespace()).map(|(place, _)| place) {
        match text.get(..end).map(read) {
            Some(Ok(shorter)) if counted(&shorter) > MOST_TERMS => break,
            Some(Ok(shorter)) => kept = Some(shorter),
            _ => {}
        }
    }
    let mut kept = kept.ok_or_else(|| Refused::Long(counted(&query)))?;
    (kept.plain, kept.cut) = (query.plain, true);
    Ok(kept)
}

fn counted(query: &Query) -> usize {
    query.wanted.len() + query.unwanted.len() + query.prefixes.len()
}

fn read(text: &str) -> Result<Query, Refused> {
    let mut query = Query::default();
    let mut rest = text;
    while let Some(open) = rest.find('"') {
        let (before, after) = rest.split_at(open);
        let left = if before.ends_with('-') {
            Some("-")
        } else {
            (before.split_whitespace().next_back() == Some("NOT")).then_some("NOT ")
        };
        words(&mut query, before.strip_suffix('-').unwrap_or(before))?;
        let after = after.get(1..).unwrap_or_default();
        let (quoted, beyond) = after.split_once('"').ok_or(Refused::Unclosed)?;
        if let Some(how) = left {
            return Err(Refused::Left(format!("{how}\"{quoted}\"")));
        }
        let phrase = sequence(quoted);
        for word in written(quoted) {
            wanted(&mut query, word);
        }
        if !phrase.is_empty() {
            plain(&mut query, quoted.trim());
            query.phrases.push(phrase);
        }
        rest = beyond;
    }
    words(&mut query, rest)?;
    if query.wanted.is_empty() && query.prefixes.is_empty() { Err(Refused::Empty) } else { Ok(query) }
}

/// Reads bare words: `OR` and `AND` are left aside (passages holding more of the words rank higher), `NOT word` is
/// `-word`.
fn words(query: &mut Query, text: &str) -> Result<(), Refused> {
    let mut negated = false;
    for token in text.split_whitespace().filter(|token| !matches!(*token, "OR" | "AND")) {
        let left = if std::mem::take(&mut negated) { Some(token) } else { token.strip_prefix('-') };
        if token == "NOT" {
            negated = true;
        } else if let Some(word) = left.filter(|word| !word.is_empty()) {
            query.unwanted.extend(terms(word).pop());
        } else if let Some(stem) = token.strip_suffix('*') {
            let prefix = folded(stem);
            if prefix.chars().count() < LEAST_PREFIX || prefix.chars().any(|letter| !letter.is_alphanumeric()) {
                return Err(Refused::Short(token.to_owned()));
            }
            if !query.prefixes.contains(&prefix) {
                query.prefixes.push(prefix);
            }
            plain(query, stem);
        } else {
            let mut any = false;
            for word in written(token) {
                wanted(query, word);
                any = true;
            }
            if any {
                plain(query, token);
            }
        }
    }
    Ok(())
}

fn plain(query: &mut Query, text: &str) {
    if !query.plain.is_empty() {
        query.plain.push(' ');
    }
    query.plain.push_str(text);
}

fn wanted(query: &mut Query, word: &str) {
    for term in terms(word) {
        if !query.wanted.contains(&term) {
            query.wanted.push(term);
        }
    }
    let whole = folded(word);
    if !query.said.contains(&whole) {
        query.said.push(whole);
    }
}

#[must_use]
pub fn holds(words: &[String], phrase: &[String]) -> bool {
    !phrase.is_empty() && words.windows(phrase.len()).any(|window| window == phrase)
}
