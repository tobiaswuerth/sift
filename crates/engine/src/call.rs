use std::time::Duration;

use sift_core::time::{Clock, Deadline};
pub use sift_search::read::View;

pub const MOST_POINTERS: usize = 20;
pub const DEFAULT_SIZE: usize = 4_000;
pub const MOST_PATIENCE: Duration = Duration::from_hours(24);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerTime {
    Within(Duration),
    OnceDone,
}

impl AnswerTime {
    pub(crate) fn until(self, clock: &dyn Clock) -> Option<Deadline> {
        match self {
            Self::Within(span) => Some(Deadline::within(clock, span)),
            Self::OnceDone => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Searched {
    pub queries: Vec<String>,
    pub filter: Option<String>,
    pub collections: Vec<String>,
    pub size: usize,
    pub compact: bool,
    pub fields: Vec<String>,
    pub timed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub pointers: Vec<String>,
    pub size: usize,
    pub shape: View,
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Syncing {
    pub collections: Vec<String>,
    pub answer: Option<AnswerTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Search(Searched),
    Read(Reading),
    Collections,
    Sync(Syncing),
    Load(Duration),
    Status,
    Stop,
}

impl Call {
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Search(_) => "search",
            Self::Read(_) => "read",
            Self::Collections => "collections",
            Self::Sync(_) => "sync",
            Self::Load(_) => "load",
            Self::Status => "status",
            Self::Stop => "stop",
        }
    }
}
