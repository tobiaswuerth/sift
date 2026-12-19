use std::io;
use std::sync::Arc;

use sift_sched::pool::{Task, spawned};

pub type Starter = Arc<dyn Fn(String, Task) -> io::Result<()> + Send + Sync>;

#[must_use]
pub fn threaded() -> Starter {
    Arc::new(|name, work| spawned(&name, work).map(|_running| ()))
}
