use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};

const UNSERVED: &str = "the engine of this home runs for a `sift mcp` or a single call and ends with it: there is no \
                        `sift serve` to stop";

#[derive(Default)]
struct Asked {
    served: bool,
    stop: bool,
}

/// Whether the engine `sift serve` runs is asked to stop; only a served engine can be stopped by a call.
#[derive(Default)]
pub struct Halt {
    asked: Mutex<Asked>,
    changed: Condvar,
}

impl Halt {
    /// Marks the engine as served, so that a stop call ends it.
    pub fn serve(&self) {
        locked(&self.asked).served = true;
    }

    pub(crate) fn ask(&self) -> Result<(), String> {
        let mut asked = locked(&self.asked);
        if !asked.served {
            return Err(UNSERVED.to_owned());
        }
        asked.stop = true;
        drop(asked);
        self.changed.notify_all();
        Ok(())
    }

    /// Waits up to `span` for a stop; whether one was asked.
    #[must_use]
    pub fn asked(&self, span: Duration) -> bool {
        awaited(&self.changed, locked(&self.asked), span, |asked| !asked.stop).stop
    }
}
