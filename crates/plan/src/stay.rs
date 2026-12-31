use std::cmp::Reverse;
use std::collections::VecDeque;
use std::time::Duration;

use sift_core::time::Moment;

pub const FIRST_STAY: Duration = Duration::from_mins(5);
pub const MOST_GAPS: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchGaps {
    seen: VecDeque<Duration>,
    last: Option<Moment>,
}

impl SearchGaps {
    pub fn mark(&mut self, at: Moment) {
        if let Some(last) = self.last.replace(at) {
            if self.seen.len() >= MOST_GAPS {
                self.seen.pop_front();
            }
            self.seen.push_back(at.since(last));
        }
    }

    #[must_use]
    pub fn stay(&self) -> Duration {
        let first = (self.seen.len() < MOST_GAPS).then_some(FIRST_STAY);
        let gaps = || self.seen.iter().copied().chain(first);
        let cost = |stay: Duration| {
            let each = |gap: Duration| if gap <= stay { gap } else { stay.saturating_add(FIRST_STAY) };
            gaps().map(each).fold(Duration::ZERO, Duration::saturating_add)
        };
        let longer = self.seen.iter().copied().filter(|gap| *gap > FIRST_STAY);
        let stays = [Duration::ZERO, FIRST_STAY].into_iter().chain(longer);
        stays.min_by_key(|stay| (cost(*stay), Reverse(*stay))).unwrap_or(FIRST_STAY)
    }
}
