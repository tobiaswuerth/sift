use std::time::Duration;

use sift_sched::chain::StageReport;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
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
    pub stages: Vec<StageReport>,
    pub elapsed: Duration,
}
