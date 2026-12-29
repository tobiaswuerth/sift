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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagesHeard {
    pub read: u64,
    pub at_work: u64,
    pub restarts: u64,
    pub losses: Option<AgentLosses>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagesReport {
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
    pub restarts: u64,
    pub left: Option<String>,
    pub ended: Option<String>,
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
    pub stages: Vec<StageReport>,
    pub waiting: Option<Shortfall>,
    pub elapsed: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Words(Box<Report>),
    Stages(Vec<StageReport>),
    Losses(Option<AgentLosses>),
}
