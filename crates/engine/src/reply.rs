use sift_sched::chain::StageReport;
use sift_search::answer::{Answer, Lines};

use sift_sync::report::{Dropped, LongFile, Loss, Skipped};

use crate::wording::first_few;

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

pub const MOST_FIELDS_LISTED: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Described {
    pub name: String,
    pub source: String,
    pub documents: u64,
    pub passages: u64,
    pub encoded: u64,
    pub numberless: u64,
    pub fields: Vec<Field>,
    pub more_fields: u64,
    pub note: Option<String>,
    pub syncing: Option<SyncPhase>,
    pub fault: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PagesReading {
    #[default]
    Idle,
    Unset,
    Next,
    Underway {
        at_work: u64,
    },
    Ended(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagesWaiting {
    pub documents: u64,
    pub pages: u64,
    pub reading: PagesReading,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelPages {
    pub model: String,
    pub pages: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagesByModel {
    pub models: Vec<ModelPages>,
    pub whole: bool,
    pub fault: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagesKnown {
    pub waiting: PagesWaiting,
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
    pub left_out: u64,
    pub by_model: PagesByModel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeftUndone {
    Nothing,
    Pages,
    Sync { collections: Vec<String> },
    SyncAndPages { collections: Vec<String> },
}

impl LeftUndone {
    #[must_use]
    pub fn told(&self, invoked: &str) -> Option<String> {
        match self {
            Self::Nothing => None,
            Self::Pages => Some(format!("pages were still being read: `{invoked} sync` goes on with them")),
            Self::Sync { collections } => {
                Some(format!("a sync of {} was still running: `{invoked} sync` finishes it", quoted(collections)))
            }
            Self::SyncAndPages { collections } => Some(format!(
                "a sync of {} was still running and pages were still to be read: `{invoked} sync` goes on with both",
                quoted(collections)
            )),
        }
    }
}

fn quoted(collections: &[String]) -> String {
    first_few(&collections.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>())
}

pub(crate) const STOPPED_READING: &str = "the engine was stopped while pages were read: `sift sync` goes on with them";
pub(crate) const SYNCED_THERE: &str =
    "the engine that serves this collection syncs it: the token it is reached with here may not";
pub(crate) const STOPPED_SYNC: &str = "the engine stopped while a sync was running: run `sift sync` again to finish it";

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
    pub restarts: u64,
    pub retaken: u64,
    pub numberless: u64,
    pub numberless_files: Vec<Skipped>,
    pub failed: Vec<Skipped>,
    pub failures: u64,
    pub lost: Vec<Loss>,
    pub losses: u64,
    pub dropped: u64,
    pub dropped_fields: Vec<Dropped>,
    pub long_files: Vec<LongFile>,
    pub note: Option<String>,
    pub fault: Option<String>,
    pub pages: PagesWaiting,
    pub elapsed_ms: u64,
}

impl Synced {
    #[must_use]
    pub(crate) fn queued(name: &str) -> Self {
        Self { name: name.to_owned(), ..Self::default() }
    }

    #[must_use]
    pub fn failed(name: &str, reason: impl std::fmt::Display) -> Self {
        Self { name: name.to_owned(), phase: SyncPhase::Done, fault: Some(reason.to_string()), ..Self::default() }
    }

    #[must_use]
    pub(crate) fn cut(self, reason: &str) -> Self {
        Self { fault: Some(reason.to_owned()), ..self }
    }

    #[must_use]
    pub fn stopped(&self) -> bool {
        self.fault.as_deref() == Some(STOPPED_SYNC)
    }

    #[must_use]
    pub const fn faulted(&self) -> bool {
        self.fault.is_some() || self.failures > 0 || !self.failed.is_empty()
    }
}

pub const MOST_DOCUMENTS_NAMED: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextlessDocument {
    pub path: String,
    pub pages: u64,
    pub without: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnreadDocument {
    pub path: String,
    pub pages: u64,
    pub unread: u64,
    pub cause: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageCount<D> {
    pub documents: u64,
    pub pages: u64,
    pub named: Vec<D>,
    pub whole: bool,
    pub fault: Option<String>,
}

pub type Textless = PageCount<TextlessDocument>;
pub type UnreadPages = PageCount<UnreadDocument>;

pub const MOST_WITHOUT_VECTOR_NAMED: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WithoutVector {
    pub named: Vec<Skipped>,
    pub fault: Option<String>,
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
    pub textless: Textless,
    pub unread: UnreadPages,
    pub pages: PagesKnown,
    pub without_vector: WithoutVector,
}

pub const PROCESSOR_WORD: &str = "the processor";

#[must_use]
pub fn device_word(card: Option<u32>) -> String {
    card.map_or_else(|| PROCESSOR_WORD.to_owned(), |card| format!("GPU {card}"))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ModelStatus {
    #[default]
    Unset,
    Unloaded,
    Loading,
    Waiting(String),
    Ready {
        device: String,
        note: Option<String>,
    },
    Unanswered(String),
    Failed(String),
}

impl ModelStatus {
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        if let Self::Ready { note, .. } = self { note.as_deref() } else { None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostedState {
    Out,
    Loading,
    Loaded,
    Leaving,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelHosted {
    pub package: String,
    pub state: HostedState,
    pub rows: u32,
    pub bytes: u64,
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceMemory {
    pub total: u64,
    pub free: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceStatus {
    pub device: String,
    pub name: String,
    pub memory: Option<DeviceMemory>,
    pub models: Vec<ModelHosted>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentStatus {
    pub agent: String,
    pub fault: Option<String>,
    pub refused: bool,
    pub put_off: bool,
    pub devices: Vec<DeviceStatus>,
    pub unplaced: Vec<ModelHosted>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Models {
    pub model: ModelStatus,
    pub ranker: ModelStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertificateState {
    Sound,
    Early,
    Ending,
    Ended,
    Unfit(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertificateStatus {
    pub file: String,
    pub begins: Option<String>,
    pub ends: Option<String>,
    pub state: CertificateState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub home: String,
    pub model: ModelStatus,
    pub ranker: ModelStatus,
    pub reader: ModelStatus,
    pub agents: Vec<AgentStatus>,
    pub door: Option<String>,
    pub certificate: Option<CertificateStatus>,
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
    Loaded(Models),
    Status(Box<Status>),
    Stopping { note: Option<String> },
}

impl Reply {
    #[must_use]
    pub fn faulted(&self) -> bool {
        match self {
            Self::Documents(documents) => !documents.failed.is_empty(),
            Self::Synced(synced) => synced.iter().any(Synced::faulted),
            Self::Answer(_) | Self::Collections(_) | Self::Loaded(_) | Self::Status(_) | Self::Stopping { .. } => false,
        }
    }
}
