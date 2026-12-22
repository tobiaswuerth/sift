use sift_sched::chain::StageReport;
use sift_search::answer::{Answer, Lines};

use sift_sync::report::{Dropped, Loss, Skipped};

pub use sift_search::fields::Field;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    pub pointer: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Documents {
    pub read: Vec<Lines>,
    pub left_out: Vec<String>,
    pub failed: Vec<Missed>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum SyncPhase {
    #[default]
    Words,
    Meaning,
    Merging,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Described {
    pub name: String,
    pub source: String,
    pub documents: u64,
    pub passages: u64,
    pub encoded: u64,
    pub fields: Vec<Field>,
    pub syncing: Option<SyncPhase>,
    pub fault: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub name: String,
    pub phase: SyncPhase,
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
    pub unchanged: u64,
    pub skipped: u64,
    pub skipped_files: Vec<Skipped>,
    pub passages: u64,
    pub encoded: u64,
    pub failed: Vec<Skipped>,
    pub failures: u64,
    pub lost: Vec<Loss>,
    pub losses: u64,
    pub dropped: u64,
    pub dropped_fields: Vec<Dropped>,
    pub fault: Option<String>,
    pub elapsed_ms: u64,
}

impl Synced {
    #[must_use]
    pub fn failed(name: &str, reason: impl std::fmt::Display) -> Self {
        Self { name: name.to_owned(), phase: SyncPhase::Done, fault: Some(reason.to_string()), ..Self::default() }
    }

    #[must_use]
    pub const fn faulted(&self) -> bool {
        self.fault.is_some() || !self.failed.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    pub described: Described,
    pub manifest: u64,
    pub segments: u64,
    pub dead: u64,
    pub encoder: Option<String>,
    pub stages: Vec<StageReport>,
    pub last: Option<Synced>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ModelStatus {
    #[default]
    Unset,
    Unloaded,
    Loading,
    Ready {
        device: String,
    },
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub home: String,
    pub model: ModelStatus,
    pub ranker: ModelStatus,
    pub door: Option<String>,
    pub config: Option<String>,
    pub tokens: Option<String>,
    pub collections: Vec<Detail>,
    pub remote: Vec<Described>,
    pub broken: Vec<Described>,
    pub held: Vec<Described>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Answer(Answer),
    Documents(Documents),
    Collections(Vec<Described>),
    Synced(Vec<Synced>),
    Status(Box<Status>),
    Stopping,
}

impl Reply {
    #[must_use]
    pub fn faulted(&self) -> bool {
        match self {
            Self::Documents(documents) => !documents.failed.is_empty(),
            Self::Synced(synced) => synced.iter().any(Synced::faulted),
            Self::Answer(_) | Self::Collections(_) | Self::Status(_) | Self::Stopping => false,
        }
    }
}
