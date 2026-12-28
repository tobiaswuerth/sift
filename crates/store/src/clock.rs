use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sift_core::time::{Clock, Moment};

pub type Calendar = Arc<dyn Fn() -> Duration + Send + Sync>;

#[must_use]
pub fn machine_calendar() -> Calendar {
    Arc::new(|| SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default())
}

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
