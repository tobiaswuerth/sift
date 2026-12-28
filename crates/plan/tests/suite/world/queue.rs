use std::collections::VecDeque;
use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::Hosting;

pub(crate) struct Call {
    pub(crate) hosting: Hosting,
    pub(crate) units: u64,
    pub(crate) search: bool,
    pub(crate) began: Moment,
    pub(crate) ends: Moment,
    pub(crate) told: Moment,
}

struct Chunk {
    units: u64,
    worth: f64,
    at: Moment,
}

#[derive(Default)]
pub(crate) struct Queue {
    chunks: VecDeque<Chunk>,
    pub(crate) searches: u64,
}

impl Queue {
    pub(crate) fn add(&mut self, units: u64, worth: f64, at: Moment) {
        self.chunks.push_back(Chunk { units, worth, at });
    }

    pub(crate) fn units(&self) -> u64 {
        self.chunks.iter().map(|chunk| chunk.units).sum()
    }

    pub(crate) fn backlog(&self, now: Moment, search: u64) -> Backlog {
        let asked = self.searches.saturating_mul(search);
        let worth: f64 = self.chunks.iter().map(|chunk| chunk.worth).sum();
        let a_unit = |chunk: &Chunk| chunk.worth / Duration::from_secs(chunk.units).as_secs_f64();
        let head = self.chunks.front().map_or(0.0, a_unit);
        let extra = Duration::from_secs(asked).as_secs_f64() * if head > 0.0 { head } else { 1.0 };
        let since = self.chunks.front().map_or(now, |chunk| chunk.at);
        Backlog { units: self.units().saturating_add(asked), searches: asked, worth: worth + extra, head, since }
    }

    pub(crate) fn take(&mut self, mut units: u64) {
        while let Some(chunk) = self.chunks.front_mut().filter(|_| units > 0) {
            let taken = chunk.units.min(units);
            let share = Duration::from_secs(taken).as_secs_f64() / Duration::from_secs(chunk.units).as_secs_f64();
            chunk.worth = chunk.worth.mul_add(-share, chunk.worth);
            chunk.units = chunk.units.saturating_sub(taken);
            units = units.saturating_sub(taken);
            if chunk.units == 0 {
                self.chunks.pop_front();
            }
        }
    }
}
