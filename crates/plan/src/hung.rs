use std::time::Duration;

use sift_core::time::Moment;

pub const WORKER_SILENT: Duration = Duration::from_secs(10);
pub const PIECE_RUNS: u32 = 3;
pub const PAUSE_AT_FIRST: Duration = Duration::from_secs(10);
pub const LONGEST_PAUSE: Duration = Duration::from_mins(5);
const PAUSE_GROWS: u32 = 2;

#[must_use]
pub fn silent(heard: Moment, now: Moment) -> bool {
    now.since(heard) >= WORKER_SILENT
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpaqueStep {
    longest: Option<Duration>,
    guess: Duration,
}

impl OpaqueStep {
    #[must_use]
    pub const fn guessed(guess: Duration) -> Self {
        Self { longest: None, guess }
    }

    pub const fn guess(&mut self, guess: Duration) {
        self.guess = guess;
    }

    pub fn take(&mut self, span: Duration) {
        self.longest = Some(self.longest.map_or(span, |longest| longest.max(span)));
    }

    #[must_use]
    pub fn usual(&self) -> Duration {
        self.longest.unwrap_or(self.guess)
    }
}

#[must_use]
pub fn pause(failures: u32) -> Duration {
    let doubled = PAUSE_GROWS.saturating_pow(failures.saturating_sub(1));
    PAUSE_AT_FIRST.saturating_mul(doubled).min(LONGEST_PAUSE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failing {
    pub times: u32,
    pub until: Option<Moment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadNews {
    Began,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LoadTurn {
    pub unbegun: bool,
    pub since: Moment,
    pub place: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retrial {
    Alone,
    Refused,
}

#[must_use]
pub const fn judged(runs: u32) -> Retrial {
    if runs >= PIECE_RUNS { Retrial::Refused } else { Retrial::Alone }
}
