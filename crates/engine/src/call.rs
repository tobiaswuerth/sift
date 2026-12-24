use std::time::Duration;

pub use sift_search::read::View;

pub const MOST_POINTERS: usize = 20;
pub const DEFAULT_SIZE: usize = 4_000;
pub const MOST_DEADLINE: Duration = Duration::from_secs(60);
pub const MOST_PATIENCE: Duration = Duration::from_hours(24);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wait {
    Nothing,
    #[default]
    Words,
    Meaning,
    Pages,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Searched {
    pub queries: Vec<String>,
    pub filter: Option<String>,
    pub collections: Vec<String>,
    pub size: usize,
    pub compact: bool,
    pub fields: Vec<String>,
    pub deadline: Option<Duration>,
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
    pub wait: Wait,
    pub patience: Duration,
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

    #[must_use]
    pub fn patience(&self) -> Duration {
        match self {
            Self::Sync(syncing) => syncing.patience,
            Self::Load(patience) => *patience,
            Self::Search(searched) => searched.deadline.unwrap_or_default(),
            Self::Read(_) | Self::Collections | Self::Status | Self::Stop => Duration::ZERO,
        }
    }
}
