use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Deadline};

const TURN_LOOK: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(crate) struct TurnOrder {
    taken: Mutex<bool>,
    freed: Condvar,
}

pub(crate) struct TurnTaken<'a> {
    order: &'a TurnOrder,
}

impl TurnOrder {
    pub(crate) fn taken(&self, clock: &dyn Clock) -> TurnTaken<'_> {
        let mut taken = locked(&self.taken);
        while *taken {
            taken = self.looked(taken, Deadline::never().left(clock));
        }
        self.begun(taken)
    }

    pub(crate) fn taken_within(&self, clock: &dyn Clock, deadline: Deadline) -> Option<TurnTaken<'_>> {
        let mut taken = locked(&self.taken);
        while *taken {
            if deadline.passed(clock) {
                return None;
            }
            taken = self.looked(taken, deadline.left(clock));
        }
        Some(self.begun(taken))
    }

    fn looked<'a>(&self, taken: MutexGuard<'a, bool>, left: Duration) -> MutexGuard<'a, bool> {
        awaited(&self.freed, taken, left.min(TURN_LOOK), |taken| *taken)
    }

    fn begun(&self, mut taken: MutexGuard<'_, bool>) -> TurnTaken<'_> {
        *taken = true;
        drop(taken);
        TurnTaken { order: self }
    }
}

impl Drop for TurnTaken<'_> {
    fn drop(&mut self) {
        *locked(&self.order.taken) = false;
        self.order.freed.notify_one();
    }
}
