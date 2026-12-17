use sift_sched::chain::Report as Stage;
use sift_search::answer::{Answer, Lines};

pub use sift_search::fields::Field;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Documents {
    pub read: Vec<Lines>,
    pub left_out: Vec<String>,
    pub failed: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Described {
    pub name: String,
    pub source: String,
    pub documents: u64,
    pub passages: u64,
    pub encoded: u64,
    pub fields: Vec<Field>,
    pub syncing: Option<String>,
    pub fault: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub name: String,
    pub state: String,
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
    pub unchanged: u64,
    pub skipped: u64,
    pub passages: u64,
    pub encoded: u64,
    pub failed: Vec<(String, String)>,
    pub failures: u64,
    pub fault: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    pub described: Described,
    pub manifest: u64,
    pub segments: u64,
    pub dead: u64,
    pub encoder: Option<String>,
    pub stages: Vec<Stage>,
    /// The outcome of the newest sync answered since the engine started, merging included.
    pub last: Option<Synced>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub home: String,
    pub model: String,
    pub door: Option<String>,
    pub collections: Vec<Detail>,
    pub remote: Vec<Described>,
    pub broken: Vec<Described>,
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
