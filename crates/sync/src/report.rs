use std::time::Duration;

use sift_sched::chain::StageReport;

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

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dropped {
    pub path: String,
    pub field: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
    pub unchanged: u64,
    pub skipped: u64,
    pub passages: u64,
    pub failed: Vec<Skipped>,
    pub failures: u64,
    pub dropped: u64,
    pub dropped_fields: Vec<Dropped>,
    pub stages: Vec<StageReport>,
    pub waiting: Option<Shortfall>,
    pub elapsed: Duration,
}
