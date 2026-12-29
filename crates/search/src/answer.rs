use std::sync::Arc;
use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::held::Asker;
use sift_core::words::starts;
use sift_encode::{Encoder, Ranker};
use sift_index::collection::Collection;

pub const MOST_PHRASINGS: usize = 20;
pub const MOST_QUERY: usize = 16_000;
pub const MOST_FILTER: usize = 2_000;
pub const MOST_SIZE: usize = 1_000_000;
pub const MOST_SHOWN_FIELDS: usize = 64;
pub const MOST_FIELD_NAMES: usize = 2_000;
const MARK_COST: usize = ",\"mark\":true".len();
const CUT_COST: usize = ",\"cut\":true".len();
pub const NEWER_HELD: &str = "held until its pages are read";
const NEWER_COST: usize = ",\"newer\":\"\"".len().saturating_add(NEWER_HELD.len());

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
    pub asker: Asker,
}

pub const PHRASE_CHECKS: u32 = 4_096;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VersionShown {
    #[default]
    Newest,
    NewerHeld,
}

impl VersionShown {
    const fn cost(self) -> usize {
        match self {
            Self::Newest => 0,
            Self::NewerHeld => NEWER_COST,
        }
    }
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
    pub version: VersionShown,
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
        total([self.at.len(), self.under.len(), self.text.len(), copies, fields, marked, self.version.cost(), cut])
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
    pub version: VersionShown,
}

impl Lines {
    #[must_use]
    pub fn cost(&self) -> usize {
        let said = [&self.rest, &self.note].map(|said| said.as_ref().map_or(0, String::len));
        total([self.at.len(), self.text.len(), total(said), fields_cost(&self.fields), self.version.cost()])
    }
}
