use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type Calendar = Arc<dyn Fn() -> Duration + Send + Sync>;

#[must_use]
pub fn machine_calendar() -> Calendar {
    Arc::new(|| SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default())
}
