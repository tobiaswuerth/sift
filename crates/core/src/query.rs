use std::collections::BTreeSet;
use std::fmt;

use crate::words::{
    APOSTROPHE, MOST_REPEATED, base_letters, clipped, folded, ignorable, seen, sequence, terms, word_folded, written,
};

pub const MOST_TERMS: usize = 64;
const LEAST_PREFIX: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub wanted: Vec<String>,
    pub unwanted: Vec<String>,
    pub phrases: Vec<Vec<String>>,
    pub either: Vec<Vec<Vec<String>>>,
    pub prefixes: Vec<String>,
    pub said: Vec<String>,
    pub plain: String,
    pub cut: bool,
    pub quotes_cut: bool,
    pub phrases_behind: usize,
}

impl Query {
    #[must_use]
    pub fn required(&self) -> Vec<&[Vec<String>]> {
        let alone = self.phrases.iter().map(std::slice::from_ref);
        alone.chain(self.either.iter().map(Vec::as_slice)).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    Unclosed,
    Left(String),
    Prefix(String),
    Unspaced(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("the query holds no word to search for: give at least one word"),
            Self::Unclosed => formatter.write_str("a quote is not closed: close it, or leave it out"),
            Self::Left(what) => {
                write!(
                    formatter,
                    "`{}` cannot be left out: only single words can, as -word",
                    clipped(what, MOST_REPEATED)
                )
            }
            Self::Prefix(prefix) => {
                let rule = format!("write at least {LEAST_PREFIX} letters or digits and end them with one *");
                write!(formatter, "`{}` is no prefix sift can search: {rule}", clipped(prefix, MOST_REPEATED))
            }
            Self::Unspaced(prefix) => {
                let advice = "sift reads some scripts letter by letter: write it without the *";
                let shown = clipped(prefix, MOST_REPEATED);
                write!(formatter, "`{shown}` is more than one word, as {advice}")
            }
        }
    }
}

impl std::error::Error for Refused {}

struct SideText<'a> {
    text: &'a str,
    quoted: bool,
    behind: bool,
}

#[derive(Default)]
struct Parsing<'a> {
    query: Query,
    unwanted: BTreeSet<String>,
    quoted: usize,
    sides: Vec<SideText<'a>>,
    joining: bool,
}

impl<'a> Parsing<'a> {
    fn words(&mut self, text: &'a str) -> Result<(), Refused> {
        let mut negated = false;
        let tokens = text.split_whitespace().map(|token| token.trim_matches(ignorable));
        for token in tokens {
            let sign = seen(token);
            match sign.as_str() {
                "" => continue,
                "OR" => {
                    self.joining = !self.sides.is_empty();
                    continue;
                }
                "AND" => {
                    self.settle();
                    continue;
                }
                _ => {}
            }
            let left = if std::mem::take(&mut negated) { Some(token) } else { token.strip_prefix('-') };
            match left.filter(|word| !word.is_empty()) {
                _ if sign == "NOT" => negated = true,
                Some(word) => self.leave_out(token, word)?,
                None => self.look_for(token)?,
            }
        }
        Ok(())
    }

    fn phrase(&mut self, before: &'a str, quoted: &'a str) -> Result<(), Refused> {
        let before = before.trim_end_matches(ignorable);
        let left = if before.ends_with('-') {
            Some("-")
        } else {
            let last = before.split_whitespace().map(seen).rfind(|sign| !sign.is_empty());
            last.is_some_and(|sign| sign == "NOT").then_some("NOT ")
        };
        self.words(before.strip_suffix('-').unwrap_or(before))?;
        if let Some(how) = left {
            return Err(Refused::Left(format!("{how}\"{}\"", seen(quoted))));
        }
        let behind = self.query.cut;
        if self.want_all(quoted) {
            plain(&mut self.query, quoted.trim());
            self.stand(SideText { text: quoted, quoted: true, behind });
        }
        Ok(())
    }

    fn stand(&mut self, side: SideText<'a>) {
        if !self.joining {
            self.settle();
        }
        self.joining = false;
        self.sides.push(side);
    }

    fn settle(&mut self) {
        self.joining = false;
        let sides = std::mem::take(&mut self.sides);
        if !sides.iter().any(|side| side.quoted) {
            return;
        }
        let mut met = BTreeSet::new();
        let mut texts: Vec<Vec<String>> = sides.iter().map(|side| sequence(side.text)).collect();
        texts.retain(|words| met.insert(words.clone()));
        let begun = !sides.iter().any(|side| side.behind) && texts.iter().all(|words| begins(&self.query, words));
        let known = match texts.as_slice() {
            [only] => self.query.phrases.contains(only),
            several => self.query.either.iter().any(|held| held == several),
        };
        if known {
            return;
        }
        if begun {
            self.hold(texts);
        } else {
            self.query.phrases_behind = self.query.phrases_behind.saturating_add(1);
        }
    }

    fn hold(&mut self, texts: Vec<Vec<String>>) {
        let room = MOST_TERMS.saturating_sub(self.quoted);
        let words = texts.iter().map(Vec::len).fold(0, usize::saturating_add);
        self.query.quotes_cut |= words > room;
        if texts.len() == 1 {
            self.quoted = self.quoted.saturating_add(words.min(room));
            let cut = texts.into_iter().map(|phrase| phrase.into_iter().take(room).collect::<Vec<String>>());
            self.query.phrases.extend(cut.filter(|phrase| !phrase.is_empty()));
        } else if words <= room {
            self.quoted = self.quoted.saturating_add(words);
            self.query.either.push(texts);
        }
    }

    fn leave_out(&mut self, token: &str, word: &str) -> Result<(), Refused> {
        if word.contains('*') || written(word).count() > 1 {
            return Err(Refused::Left(seen(token)));
        }
        self.settle();
        let left = terms(word).pop().filter(|term| self.unwanted.insert(term.clone()));
        self.query.unwanted.extend(left);
        Ok(())
    }

    fn look_for(&mut self, token: &'a str) -> Result<(), Refused> {
        if let Some(stem) = token.strip_suffix('*') {
            let prefix = beginning(token, stem)?;
            self.settle();
            if !self.query.prefixes.contains(&prefix) && self.admits() {
                self.query.prefixes.push(prefix);
            }
            plain(&mut self.query, stem);
            return Ok(());
        }
        if token.contains('*') {
            return Err(Refused::Prefix(seen(token)));
        }
        let behind = self.query.cut;
        if self.want_all(token) {
            plain(&mut self.query, token);
            self.stand(SideText { text: token, quoted: false, behind });
        }
        Ok(())
    }

    fn want_all(&mut self, text: &str) -> bool {
        let mut any = false;
        for word in written(text) {
            self.want(word);
            any = true;
        }
        any
    }

    fn want(&mut self, word: &str) {
        let whole = word_folded(word);
        let room = room(&self.query);
        let mut met = BTreeSet::new();
        let mut fresh = terms(word);
        fresh.retain(|term| !self.query.wanted.contains(term) && met.insert(term.clone()));
        if fresh.len() > room {
            self.query.cut = true;
            fresh.sort_by_key(|term| *term != whole);
            fresh.truncate(room);
        }
        self.query.wanted.extend(fresh);
        if self.query.wanted.contains(&whole) && !self.query.said.contains(&whole) {
            self.query.said.push(whole);
        }
    }

    const fn admits(&mut self) -> bool {
        let room = room(&self.query) > 0;
        self.query.cut |= !room;
        room
    }
}

const fn room(query: &Query) -> usize {
    MOST_TERMS.saturating_sub(query.wanted.len().saturating_add(query.prefixes.len()))
}

fn begins(query: &Query, words: &[String]) -> bool {
    words.first().is_some_and(|word| query.wanted.contains(word))
}

fn beginning(token: &str, stem: &str) -> Result<String, Refused> {
    let whole = folded(stem);
    let prefix = whole.trim_start_matches(APOSTROPHE);
    let letters: Vec<char> = base_letters(prefix).filter(|letter| *letter != APOSTROPHE).collect();
    let short = letters.len() < LEAST_PREFIX || prefix.ends_with(APOSTROPHE);
    if short || letters.iter().any(|letter| !letter.is_alphanumeric()) {
        return Err(Refused::Prefix(seen(token)));
    }
    if written(prefix).nth(1).is_some() {
        return Err(Refused::Unspaced(seen(token)));
    }
    Ok(prefix.to_owned())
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
    reading.settle();
    if reading.query.wanted.is_empty() && reading.query.prefixes.is_empty() {
        return Err(Refused::Empty);
    }
    Ok(reading.query)
}

fn plain(query: &mut Query, text: &str) {
    if !query.plain.is_empty() {
        query.plain.push(' ');
    }
    query.plain.push_str(text);
}

#[must_use]
pub fn holds(words: &[String], phrase: &[String]) -> bool {
    !phrase.is_empty() && words.windows(phrase.len()).any(|window| window == phrase)
}
