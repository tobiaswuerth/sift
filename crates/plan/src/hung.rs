use std::time::Duration;

use sift_core::time::Moment;

pub const WORKER_SILENT: Duration = Duration::from_secs(10);
pub const OPAQUE_TIMES: u32 = 10;
pub const PIECE_RUNS: u32 = 3;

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

    #[must_use]
    pub fn overdue(&self, began: Moment, now: Moment) -> bool {
        now.since(began) > self.usual().saturating_mul(OPAQUE_TIMES)
    }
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
