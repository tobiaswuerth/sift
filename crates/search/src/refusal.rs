use std::fmt;

use sift_core::filter::Unfiltered;
use sift_core::query::Refused;
use sift_core::words::clipped;
use sift_store::failure::Failure;

use crate::answer::{
    MOST_FIELD_NAMES, MOST_FILTER, MOST_PHRASINGS, MOST_QUERY, MOST_SHOWN_FIELDS, MOST_SIZE, NEWER_HELD, Request, total,
};

const MOST_POINTER_SAID: usize = 1_000;
const READ_FAILED: &str = "it could not be read from its store: ask again, and sync its collection if this stays";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinesHeld {
    UpTo(u32),
    Within { first: u32, last: u32 },
    Nothing,
    ToBeRead,
    PagesUnread(u64),
    ReadWithoutText,
    PagesRefused { pages: u64, reason: String },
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
            Self::ToBeRead => write!(f, "is {NEWER_HELD}: `sift status` says how far they are"),
            Self::PagesUnread(pages) => {
                let unread = if *pages == 1 { "1 page is".to_owned() } else { format!("{pages} pages are") };
                write!(f, "holds no text: {unread} not read, as no reading model was set: set one and sync again")
            }
            Self::ReadWithoutText => f.write_str("holds no text: the reading model read its pages and found none"),
            Self::PagesRefused { pages: 1, reason } => write!(f, "holds no text: its page could not be read: {reason}"),
            Self::PagesRefused { pages, reason } => {
                write!(f, "holds no text: {pages} of its pages could not be read, the first as follows: {reason}")
            }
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

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(refused) => refused.fmt(f),
            Self::Store(_) => f.write_str(READ_FAILED),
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
