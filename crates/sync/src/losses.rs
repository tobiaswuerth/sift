use sift_encode::WorkerFault;

use crate::report::{AgentLosses, Heard};

const SEVERAL: u32 = 2;
pub(crate) const MOST_RUNS: u32 = 3;

pub(crate) fn several(agent: &str, times: u32) -> Option<AgentLosses> {
    (times >= SEVERAL).then(|| AgentLosses { agent: agent.to_owned(), times })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct WorkRuns {
    ended: u32,
    lost: u32,
}

impl WorkRuns {
    pub(crate) const fn after(self, fault: &WorkerFault) -> Self {
        if matches!(fault, WorkerFault::Lost(_)) {
            Self { lost: self.lost.saturating_add(1), ..self }
        } else {
            Self { ended: self.ended.saturating_add(1), ..self }
        }
    }

    pub(crate) const fn lost(self) -> u32 {
        self.lost
    }

    pub(crate) const fn left(self) -> u32 {
        MOST_RUNS.saturating_sub(if self.ended > self.lost { self.ended } else { self.lost })
    }
}

#[derive(Default)]
pub(crate) struct LossesTold {
    now: Option<AgentLosses>,
    told: Option<AgentLosses>,
}

impl LossesTold {
    pub(crate) fn note(&mut self, now: Option<AgentLosses>) {
        self.now = now;
    }

    pub(crate) fn fresh(&mut self, over: fn(Option<AgentLosses>) -> Heard) -> Option<Heard> {
        (self.now != self.told).then(|| {
            self.told.clone_from(&self.now);
            over(self.now.clone())
        })
    }
}
