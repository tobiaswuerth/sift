use std::time::{Duration, Instant};

use sift_core::time::{Clock, Moment};

pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self { origin: Instant::now() }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Moment {
        Moment::at(u64::try_from(self.origin.elapsed().as_nanos()).unwrap_or(u64::MAX))
    }

    fn rest(&self, span: Duration) {
        std::thread::sleep(span);
    }
}
