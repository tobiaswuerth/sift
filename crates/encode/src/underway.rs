use std::collections::HashSet;
use std::time::Duration;

use sift_core::time::Moment;

pub const MOST_BATCHES: usize = 2;
pub const MOST_SENT: usize = 8;

#[derive(Default)]
pub(crate) struct Underway {
    calls: HashSet<u64>,
    batches: HashSet<u64>,
    owing: Option<Moment>,
}

impl Underway {
    pub(crate) fn roomy(&self) -> bool {
        self.calls.len() < MOST_SENT
    }

    pub(crate) fn roomy_for_a_batch(&self) -> bool {
        self.roomy() && self.batches.len() < MOST_BATCHES
    }

    pub(crate) fn send(&mut self, id: u64, now: Moment) {
        self.calls.insert(id);
        self.owing.get_or_insert(now);
    }

    pub(crate) fn send_batch(&mut self, id: u64, now: Moment) {
        self.batches.insert(id);
        self.send(id, now);
    }

    pub(crate) fn land(&mut self, id: u64, now: Moment) {
        self.calls.remove(&id);
        self.batches.remove(&id);
        self.owing = if self.calls.is_empty() { None } else { Some(now) };
    }

    pub(crate) fn holds(&self, id: u64) -> bool {
        self.calls.contains(&id)
    }

    pub(crate) fn silent_for(&self, now: Moment) -> Duration {
        self.owing.map_or(Duration::ZERO, |since| now.since(since))
    }
}
