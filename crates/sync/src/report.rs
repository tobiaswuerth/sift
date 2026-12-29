use std::collections::BTreeSet;
use std::time::Duration;

use sift_sched::chain::StageReport;

pub const MOST_NAMED: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortfall {
    pub free: u64,
    pub needed: u64,
}

impl std::fmt::Display for Shortfall {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "a merge waits for space: it needs {} bytes and {} are free", self.needed, self.free)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentLosses {
    pub agent: String,
    pub times: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostWork {
    Passages,
    Page,
}

impl AgentLosses {
    #[must_use]
    pub fn over(&self, work: LostWork) -> String {
        let Self { agent, times } = self;
        let held = match work {
            LostWork::Passages => "passages",
            LostWork::Page => "page",
        };
        format!("the agent at {agent} was lost {times} times while it held the same {held}")
    }
}

pub(crate) fn remember<T: Ord>(named: &mut BTreeSet<T>, one: T) {
    named.insert(one);
    if named.len() > MOST_NAMED {
        named.pop_last();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedUpTo<T> {
    pub count: u64,
    pub named: BTreeSet<T>,
}

pub type NamedFiles = NamedUpTo<String>;
pub type FilesLeft = NamedUpTo<Skipped>;

impl<T> Default for NamedUpTo<T> {
    fn default() -> Self {
        Self { count: 0, named: BTreeSet::new() }
    }
}

impl<T: Ord> NamedUpTo<T> {
    pub(crate) fn add(&mut self, one: T) {
        self.count = self.count.saturating_add(1);
        remember(&mut self.named, one);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileNeeding {
    pub path: String,
    pub needed: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WithoutRoom {
    pub count: u64,
    pub named: BTreeSet<FileNeeding>,
    pub free: u64,
}

impl WithoutRoom {
    pub(crate) fn add(&mut self, file: FileNeeding, free: u64) {
        self.free = if self.count == 0 { free } else { self.free.min(free) };
        self.count = self.count.saturating_add(1);
        remember(&mut self.named, file);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecallCause {
    ModelTakenOut,
    ModelReplaced,
    AgentTakenOut,
    AgentReplaced,
    OtherModelChanged,
    Unlent(String),
    Yielded,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadingEnd {
    Recalled(RecallCause),
    Failed(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldBack {
    pub documents: u64,
    pub pages_left: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PagesAtWork {
    pub finished: u64,
    pub held: HeldBack,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PagesEntered {
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
}

impl PagesEntered {
    pub(crate) const fn plus(self, other: Self) -> Self {
        Self {
            read: self.read.saturating_add(other.read),
            cut: self.cut.saturating_add(other.cut),
            refused: self.refused.saturating_add(other.refused),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadingTold {
    pub entered: PagesEntered,
    pub held: HeldBack,
    pub at_most: bool,
    pub without_room: Option<WithoutRoom>,
    pub left: FilesLeft,
    pub lost_readings: NamedFiles,
    pub ended: Option<ReadingEnd>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loss {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dropped {
    pub path: String,
    pub field: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LongFile {
    pub path: String,
    pub turns: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnteredLate {
    pub added: u64,
    pub changed: u64,
    pub passages: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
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
    pub meaning: Option<String>,
    pub recalled: Option<RecallCause>,
    pub stages: Vec<StageReport>,
    pub waiting: Option<Shortfall>,
    pub reading: ReadingTold,
    pub entered_late: EnteredLate,
    pub elapsed: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Words(Box<Report>),
    AllButPages(Box<Report>),
    Stages(Vec<StageReport>),
    Losses(Option<AgentLosses>),
    Pages(PagesAtWork),
    PageLosses(Option<AgentLosses>),
    LinkLost,
    Readings(ReadingsSoFar),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadingsSoFar {
    Unwritten,
    InTheStore,
}
