use std::collections::BTreeSet;
use std::fmt;

use crate::words::{base_letters, folded, ignorable, sequence, terms, written};

pub const MOST_TERMS: usize = 64;
const LEAST_PREFIX: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub wanted: Vec<String>,
    pub unwanted: Vec<String>,
    pub phrases: Vec<Vec<String>>,
    pub prefixes: Vec<String>,
    pub said: Vec<String>,
    pub plain: String,
    pub cut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    Unclosed,
    Left(String),
    Prefix(String),
    Long(usize),
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("the query holds no word to search for: give at least one word"),
            Self::Unclosed => formatter.write_str("a quote is not closed: close it, or leave it out"),
            Self::Left(what) => write!(formatter, "`{what}` cannot be left out: only single words can, as -word"),
            Self::Prefix(prefix) => {
                let rule = format!("write at least {LEAST_PREFIX} letters or digits and end them with one *");
                write!(formatter, "`{prefix}` is no prefix sift can search: {rule}")
            }
            Self::Long(count) => write!(formatter, "the query holds {count} words: keep it to {MOST_TERMS}"),
        }
    }
}

impl std::error::Error for Refused {}

struct Within {
    wanted: usize,
    unwanted: usize,
    phrases: usize,
    prefixes: usize,
    said: usize,
}

#[derive(Default)]
struct Parsing {
    query: Query,
    fitting: Option<Within>,
    quoted: BTreeSet<String>,
    repeated: usize,
}

impl Parsing {
    const fn counted(&self) -> usize {
        let Query { wanted, unwanted, prefixes, .. } = &self.query;
        wanted.len().saturating_add(unwanted.len()).saturating_add(prefixes.len()).saturating_add(self.repeated)
    }

    const fn settle(&mut self) {
        let query = &self.query;
        if self.counted() <= MOST_TERMS && !(query.wanted.is_empty() && query.prefixes.is_empty()) {
            self.fitting = Some(Within {
                wanted: query.wanted.len(),
                unwanted: query.unwanted.len(),
                phrases: query.phrases.len(),
                prefixes: query.prefixes.len(),
                said: query.said.len(),
            });
        }
    }

    fn words(&mut self, text: &str) -> Result<(), Refused> {
        let mut negated = false;
        let tokens = text.split_whitespace().map(|token| token.trim_matches(ignorable));
        for token in tokens.filter(|token| !matches!(*token, "" | "OR" | "AND")) {
            let left = if std::mem::take(&mut negated) { Some(token) } else { token.strip_prefix('-') };
            match left.filter(|word| !word.is_empty()) {
                _ if token == "NOT" => negated = true,
                Some(word) => leave_out(&mut self.query, token, word)?,
                None => look_for(&mut self.query, token)?,
            }
            self.settle();
        }
        Ok(())
    }

    fn phrase(&mut self, before: &str, quoted: &str) -> Result<(), Refused> {
        let left = if before.ends_with('-') {
            Some("-")
        } else {
            (before.split_whitespace().next_back() == Some("NOT")).then_some("NOT ")
        };
        self.words(before.strip_suffix('-').unwrap_or(before))?;
        if let Some(how) = left {
            return Err(Refused::Left(format!("{how}\"{quoted}\"")));
        }
        let phrase = sequence(quoted);
        for word in written(quoted) {
            want(&mut self.query, word);
        }
        if !phrase.is_empty() {
            plain(&mut self.query, quoted.trim());
            self.hold(phrase);
        }
        self.settle();
        Ok(())
    }

    fn hold(&mut self, phrase: Vec<String>) {
        if self.query.phrases.contains(&phrase) {
            return;
        }
        for word in &phrase {
            if !self.quoted.insert(word.clone()) {
                self.repeated = self.repeated.saturating_add(1);
            }
        }
        self.query.phrases.push(phrase);
    }

    fn cut(mut self) -> Result<Query, Refused> {
        let count = self.counted();
        if count <= MOST_TERMS {
            return Ok(self.query);
        }
        let fitting = self.fitting.ok_or(Refused::Long(count))?;
        let query = &mut self.query;
        query.wanted.truncate(fitting.wanted);
        query.unwanted.truncate(fitting.unwanted);
        query.phrases.truncate(fitting.phrases);
        query.prefixes.truncate(fitting.prefixes);
        query.said.truncate(fitting.said);
        query.cut = true;
        Ok(self.query)
    }
}

pub fn parsed(text: &str) -> Result<Query, Refused> {
    let mut reading = Parsing::default();
    let mut rest = text;
    while let Some(open) = rest.find('"') {
        let (before, after) = rest.split_at(open);
        let after = after.get(1..).unwrap_or_default();
        let (quoted, beyond) = after.split_once('"').ok_or(Refused::Unclosed)?;
        reading.phrase(before, quoted)?;
        rest = beyond;
    }
    reading.words(rest)?;
    if reading.query.wanted.is_empty() && reading.query.prefixes.is_empty() {
        return Err(Refused::Empty);
    }
    reading.cut()
}

fn leave_out(query: &mut Query, token: &str, word: &str) -> Result<(), Refused> {
    if word.contains('*') || written(word).count() > 1 {
        return Err(Refused::Left(token.to_owned()));
    }
    query.unwanted.extend(terms(word).pop());
    Ok(())
}

fn look_for(query: &mut Query, token: &str) -> Result<(), Refused> {
    if let Some(stem) = token.strip_suffix('*') {
        let prefix = folded(stem);
        let letters: Vec<char> = base_letters(&prefix).collect();
        if letters.len() < LEAST_PREFIX || letters.iter().any(|letter| !letter.is_alphanumeric()) {
            return Err(Refused::Prefix(token.to_owned()));
        }
        if !query.prefixes.contains(&prefix) {
            query.prefixes.push(prefix);
        }
        plain(query, stem);
        return Ok(());
    }
    if token.contains('*') {
        return Err(Refused::Prefix(token.to_owned()));
    }
    let mut any = false;
    for word in written(token) {
        want(query, word);
        any = true;
    }
    if any {
        plain(query, token);
    }
    Ok(())
}

fn plain(query: &mut Query, text: &str) {
    if !query.plain.is_empty() {
        query.plain.push(' ');
    }
    query.plain.push_str(text);
}

fn want(query: &mut Query, word: &str) {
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
