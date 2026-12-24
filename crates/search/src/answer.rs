use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::filter::Unfiltered;
use sift_core::query::Refused;
use sift_core::words::{clipped, starts};
use sift_encode::{Encoder, Ranker};
use sift_index::collection::Collection;
use sift_store::failure::Failure;

pub const MOST_PHRASINGS: usize = 20;
pub const MOST_QUERY: usize = 16_000;
pub const MOST_FILTER: usize = 2_000;
pub const MOST_SIZE: usize = 1_000_000;
pub const MOST_SHOWN_FIELDS: usize = 64;
pub const MOST_FIELD_NAMES: usize = 2_000;
pub const READ_LATE: &str = "the time ran out before it was read: ask again, or for less at once";
const READ_FAILED: &str = "it could not be read from its store: ask again, and sync its collection if this stays";
const MOST_POINTER_SAID: usize = 1_000;
const MARK_COST: usize = ",\"mark\":true".len();
const CUT_COST: usize = ",\"cut\":true".len();

#[derive(Clone)]
pub struct Scope {
    pub name: String,
    pub collection: Arc<Collection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reasons {
    Told,
    Withheld,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub queries: Vec<String>,
    pub size: usize,
    pub filter: Option<String>,
    pub compact: bool,
    pub fields: Vec<String>,
    pub phrase_checks: u32,
    pub reasons: Reasons,
}

impl Request {
    #[must_use]
    pub fn one(query: &str, size: usize) -> Self {
        Self {
            queries: vec![query.to_owned()],
            size,
            filter: None,
            compact: false,
            fields: Vec::new(),
            phrase_checks: PHRASE_CHECKS,
            reasons: Reasons::Told,
        }
    }
}

#[derive(Default)]
pub enum Offer<M: ?Sized> {
    #[default]
    Off,
    Unencoded,
    Unready(String),
    Ready(Arc<M>),
}

#[derive(Default)]
pub struct Learned {
    pub meaning: Offer<dyn Encoder>,
    pub ranking: Offer<dyn Ranker>,
}

pub const PHRASE_CHECKS: u32 = 20_000;
pub const LATE: &str = "the deadline passed before the answer was whole";
pub const UNMEANT_IN_TIME: &str = "meaning was left out, as the time ran out before the model answered";
pub const UNRANKED_IN_TIME: &str = "the hits were not ranked by the model, as the time ran out before it answered";
pub const LACKING: &str = "is searched in part until its next sync, as a file of its store cannot be used";

pub(crate) fn total(parts: impl IntoIterator<Item = usize>) -> usize {
    parts.into_iter().fold(0, usize::saturating_add)
}

pub(crate) fn fields_cost(fields: &[FieldValue]) -> usize {
    total(fields.iter().map(|field| total([field.name.len(), field.value.len()])))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Whole,
    Bare,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub at: String,
    pub under: String,
    pub text: String,
    pub copies: Vec<String>,
    pub phrasings: Vec<u32>,
    pub fields: Vec<FieldValue>,
    pub marked: bool,
    pub cut: bool,
    pub focus: Option<usize>,
}

impl Hit {
    #[must_use]
    pub fn cost(&self) -> usize {
        let copies = total(self.copies.iter().map(String::len));
        let fields = fields_cost(&self.fields);
        let marked = if self.marked { MARK_COST } else { 0 };
        let cut = if self.cut { CUT_COST } else { 0 };
        total([self.at.len(), self.under.len(), self.text.len(), copies, fields, marked, cut])
    }

    pub(crate) fn begin_at(&mut self, from: usize) {
        let start = self.text.ceil_char_boundary(from);
        if start > 0 && start < self.text.len() {
            self.text.drain(..start);
            self.focus = self.focus.map(|focus| focus.saturating_sub(start));
            self.cut = true;
        }
    }

    pub(crate) fn room(&self, budget: usize) -> usize {
        let marker = if self.cut { 0 } else { CUT_COST };
        let held = self.cost().saturating_sub(self.text.len()).saturating_add(marker);
        budget.saturating_sub(held)
    }

    fn cut_to(&mut self, budget: usize) -> bool {
        let Some(focus) = self.focus else { return false };
        let room = self.room(budget);
        let most = self.text.len().saturating_sub(room);
        let earliest = focus.saturating_sub(room.div_euclid(2));
        let begun = starts(&self.text).into_iter().find(|start| *start >= earliest).filter(|_| earliest > 0);
        self.begin_at(begun.unwrap_or(0).min(most));
        let end = self.text.floor_char_boundary(room);
        if end == 0 {
            return false;
        }
        self.text.truncate(end);
        self.cut = true;
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub word: String,
    pub nearest: Option<String>,
}

pub const STEPS: [&str; 6] = ["parse", "words", "encode", "vectors", "rank", "assemble"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timed {
    pub step: &'static str,
    pub took: Duration,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub absent: Vec<Missing>,
    pub hits: Vec<Hit>,
    pub left_out: Vec<String>,
    pub more: u64,
    pub partial: Option<String>,
    pub steps: Vec<Timed>,
}

impl Answer {
    #[must_use]
    pub fn cost(&self) -> usize {
        total([total(self.hits.iter().map(Hit::cost)), total(self.left_out.iter().map(String::len)), self.noted()])
    }

    #[must_use]
    pub fn noted(&self) -> usize {
        let absent = self
            .absent
            .iter()
            .map(|missing| total([missing.word.len(), missing.nearest.as_ref().map_or(0, String::len)]));
        total([self.partial.as_ref().map_or(0, String::len), total(absent)])
    }

    pub fn fit(&mut self, size: usize) {
        while self.cost() > size {
            if self.trimmed(size) {
                continue;
            }
            let Some(_) = self.left_out.pop().or_else(|| self.hits.pop().map(|hit| hit.at)) else {
                break;
            };
            self.more = self.more.saturating_add(1);
        }
    }

    fn trimmed(&mut self, size: usize) -> bool {
        let over = self.cost().saturating_sub(size);
        let Some(place) = self.hits.iter().rposition(|hit| !hit.text.is_empty()) else { return false };
        let Some(hit) = self.hits.get_mut(place) else { return false };
        let left = hit.cost().saturating_sub(over);
        if hit.focus.is_some() {
            return hit.cut_to(left);
        }
        let whole = self.hits.remove(place);
        self.left_out.insert(0, whole.at);
        true
    }

    pub fn place(&mut self, budget: &mut usize, hit: Hit, form: Form) {
        let mut hit = hit;
        if form == Form::Whole && !hit.text.is_empty() && hit.cost() > *budget {
            hit.cut_to(*budget);
        }
        let fits = (form == Form::Bare || !hit.text.is_empty()) && hit.cost() <= *budget;
        if fits {
            *budget = budget.saturating_sub(hit.cost());
            self.hits.push(hit);
        } else if hit.at.len() <= *budget {
            *budget = budget.saturating_sub(hit.at.len());
            self.left_out.push(hit.at);
        } else {
            self.more = self.more.saturating_add(1);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lines {
    pub at: String,
    pub text: String,
    pub rest: Option<String>,
    pub note: Option<String>,
    pub fields: Vec<FieldValue>,
}

impl Lines {
    #[must_use]
    pub fn cost(&self) -> usize {
        let said = [&self.rest, &self.note].map(|said| said.as_ref().map_or(0, String::len));
        total([self.at.len(), self.text.len(), total(said), fields_cost(&self.fields)])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinesHeld {
    UpTo(u32),
    Within { first: u32, last: u32 },
    Nothing,
    PagesToRead(u64),
}

impl fmt::Display for LinesHeld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UpTo(last) => {
                write!(f, "asks for lines past the document's last line, {last}: ask for lines up to {last}")
            }
            Self::Within { first, last } => write!(
                f,
                "asks for lines outside its place, which holds lines {first}-{last} of the document: ask for lines \
                 among them"
            ),
            Self::Nothing => f.write_str("is empty: it holds no text to read"),
            Self::PagesToRead(1) => f.write_str("holds no text yet: 1 page waits for the reading model"),
            Self::PagesToRead(pages) => write!(f, "holds no text yet: {pages} pages wait for the reading model"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Query(Refused),
    Store(Failure),
    Pointer(String),
    Past { pointer: String, held: LinesHeld },
    Place { pointer: String, available: String },
    Unknown(String),
    Unread { pointer: String, reason: String },
    Lacking { pointer: String, reason: String },
    Request(String),
    Filter(Unfiltered),
}

#[must_use]
pub fn shown_pointer(pointer: &str) -> String {
    clipped(pointer, MOST_POINTER_SAID)
}

const fn unread(failure: &Failure) -> &'static str {
    if matches!(failure, Failure::Late(_)) { READ_LATE } else { READ_FAILED }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(refused) => refused.fmt(f),
            Self::Store(failure) => f.write_str(unread(failure)),
            Self::Pointer(pointer) => {
                write!(
                    f,
                    "`{}` is not an address: write it as collection/path or collection/path#key, adding :first-last for lines",
                    shown_pointer(pointer)
                )
            }
            Self::Past { pointer, held } => write!(f, "`{}` {held}", shown_pointer(pointer)),
            Self::Place { pointer, available } => {
                write!(f, "`{}` names no place: the document holds {available}", shown_pointer(pointer))
            }
            Self::Unread { pointer, reason } => {
                write!(f, "`{}` could not be read at the last sync: {reason}", shown_pointer(pointer))
            }
            Self::Lacking { pointer, reason } => {
                write!(f, "`{}` cannot be read now: its collection {reason}", shown_pointer(pointer))
            }
            Self::Unknown(path) => {
                write!(f, "no document `{}` is held: take the pointer from a search hit", shown_pointer(path))
            }
            Self::Request(what) => f.write_str(what),
            Self::Filter(unfiltered) => unfiltered.fmt(f),
        }
    }
}

impl Refusal {
    #[must_use]
    pub const fn store(&self) -> Option<&Failure> {
        if let Self::Store(failure) = self { Some(failure) } else { None }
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

pub fn check(request: &Request) -> Result<(), Refusal> {
    let refused = |what: String| Err(Refusal::Request(what));
    if request.queries.is_empty() || request.queries.len() > MOST_PHRASINGS {
        return refused(format!("give between 1 and {MOST_PHRASINGS} phrasings, not {}", request.queries.len()));
    }
    if let Some(long) = request.queries.iter().find(|query| query.len() > MOST_QUERY) {
        return refused(format!("a phrasing holds {} bytes: keep each to {MOST_QUERY}", long.len()));
    }
    if request.filter.as_ref().is_some_and(|filter| filter.len() > MOST_FILTER) {
        return refused(format!("the filter holds more than {MOST_FILTER} bytes"));
    }
    if request.size > MOST_SIZE {
        return refused(format!("size {} is past the largest answer, {MOST_SIZE} bytes", request.size));
    }
    check_fields(&request.fields)
}

pub(crate) fn check_fields(names: &[String]) -> Result<(), Refusal> {
    if names.len() > MOST_SHOWN_FIELDS {
        return Err(Refusal::Request(format!("give at most {MOST_SHOWN_FIELDS} fields to show, not {}", names.len())));
    }
    if total(names.iter().map(String::len)) > MOST_FIELD_NAMES {
        let said = format!("the names of the fields to show hold more than {MOST_FIELD_NAMES} bytes");
        return Err(Refusal::Request(said));
    }
    Ok(())
}
