use std::fmt;
use std::time::Duration;

use sift_core::query::Refused;
use sift_store::failure::Failure;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub query: String,
    pub size: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub at: String,
    pub under: String,
    pub text: String,
    pub copies: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub hits: Vec<Hit>,
    pub left_out: Vec<String>,
    pub more: u64,
    pub partial: Option<String>,
    pub steps: Vec<(&'static str, Duration)>,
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
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(refused) => refused.fmt(formatter),
            Self::Store(failure) => failure.fmt(formatter),
            Self::Pointer(pointer) => {
                write!(formatter, "`{pointer}` names no lines: write a pointer as path:first-last")
            }
            Self::Unknown(path) => {
                write!(formatter, "no document `{path}` is held: take the path from a search hit")
            }
        }
    }
}

impl std::error::Error for Refusal {}

impl From<Refused> for Refusal {
    fn from(refused: Refused) -> Self {
        Self::Query(refused)
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self::Store(failure)
    }
}
