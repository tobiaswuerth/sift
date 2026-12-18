use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use sift_core::filter::Unfiltered;
use sift_core::query::Refused;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_store::failure::Failure;

pub const MOST_PHRASINGS: usize = 20;
pub const MOST_QUERY: usize = 2_000;
pub const MOST_SIZE: usize = 1_000_000;

#[derive(Clone)]
pub struct Scope {
    pub name: String,
    pub collection: Arc<Collection>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub queries: Vec<String>,
    pub size: usize,
    pub filter: Option<String>,
}

impl Request {
    #[must_use]
    pub fn one(query: &str, size: usize) -> Self {
        Self { queries: vec![query.to_owned()], size, filter: None }
    }
}

/// What the meaning leg of a search has: no model is set, a model that cannot answer now and why, or its encoder.
#[derive(Clone, Copy)]
pub enum Encoding<'a> {
    Off,
    Unready(&'a str),
    Ready(&'a Arc<dyn Encoder>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub at: String,
    pub under: String,
    pub text: String,
    pub copies: Vec<String>,
    pub phrasings: Vec<u32>,
}

impl Hit {
    /// What the hit costs of an answer's size when its text is shown.
    #[must_use]
    pub fn cost(&self) -> usize {
        let copies: usize = self.copies.iter().map(String::len).sum();
        self.at.len() + self.under.len() + self.text.len() + copies
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub absent: Vec<(String, Option<String>)>,
    pub hits: Vec<Hit>,
    pub left_out: Vec<String>,
    pub more: u64,
    pub partial: Option<String>,
    pub steps: Vec<(&'static str, Duration)>,
}

impl Answer {
    /// What the answer costs of its size: its hits with their text, its pointers, and its notes.
    #[must_use]
    pub fn cost(&self) -> usize {
        self.hits.iter().map(Hit::cost).sum::<usize>()
            + self.left_out.iter().map(String::len).sum::<usize>()
            + self.noted()
    }

    /// What the answer's notes cost of its size: what it lacks, and the absent words with their nearest ones.
    #[must_use]
    pub fn noted(&self) -> usize {
        let absent = self.absent.iter().map(|(word, nearest)| word.len() + nearest.as_ref().map_or(0, String::len));
        self.partial.as_ref().map_or(0, String::len) + absent.sum::<usize>()
    }

    /// Keeps the answer within `size`: pointers, then hits, are left out from the last, and counted in `more`.
    pub fn fit(&mut self, size: usize) {
        while self.cost() > size && self.left_out.pop().or_else(|| self.hits.pop().map(|hit| hit.at)).is_some() {
            self.more = self.more.saturating_add(1);
        }
    }

    pub fn place(&mut self, budget: &mut usize, hit: Hit) {
        let cost = hit.cost();
        if !hit.text.is_empty() && cost <= *budget {
            *budget -= cost;
            self.hits.push(hit);
        } else if hit.at.len() <= *budget {
            *budget -= hit.at.len();
            self.left_out.push(hit.at);
        } else {
            self.more += 1;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lines {
    pub at: String,
    pub text: String,
    pub rest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Query(Refused),
    Store(Failure),
    Pointer(String),
    Unknown(String),
    /// A document the last sync could not read, with why.
    Unread(String, String),
    Request(String),
    Filter(Unfiltered),
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(refused) => refused.fmt(formatter),
            Self::Store(failure) => failure.fmt(formatter),
            Self::Pointer(pointer) => {
                write!(formatter, "`{pointer}` names no lines: write a pointer as collection/path:first-last")
            }
            Self::Unread(path, reason) => write!(formatter, "`{path}` could not be read at the last sync: {reason}"),
            Self::Unknown(path) => {
                write!(formatter, "no document `{path}` is held: take the pointer from a search hit")
            }
            Self::Request(what) => formatter.write_str(what),
            Self::Filter(unfiltered) => unfiltered.fmt(formatter),
        }
    }
}

impl std::error::Error for Refusal {}

impl From<Refused> for Refusal {
    fn from(refused: Refused) -> Self {
        Self::Query(refused)
    }
}

impl From<Unfiltered> for Refusal {
    fn from(unfiltered: Unfiltered) -> Self {
        Self::Filter(unfiltered)
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self::Store(failure)
    }
}

pub fn checked(request: &Request) -> Result<(), Refusal> {
    let refused = |what: String| Err(Refusal::Request(what));
    if request.queries.is_empty() || request.queries.len() > MOST_PHRASINGS {
        return refused(format!("give between 1 and {MOST_PHRASINGS} phrasings, not {}", request.queries.len()));
    }
    if let Some(long) = request.queries.iter().find(|query| query.len() > MOST_QUERY) {
        return refused(format!("a phrasing holds {} characters: keep each under {MOST_QUERY}", long.len()));
    }
    if request.filter.as_ref().is_some_and(|filter| filter.len() > MOST_QUERY) {
        return refused(format!("the filter holds more than {MOST_QUERY} characters"));
    }
    if request.size > MOST_SIZE {
        return refused(format!("size {} is past the largest answer, {MOST_SIZE} characters", request.size));
    }
    Ok(())
}
