use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};

#[derive(Default)]
pub(crate) struct CallsOut {
    out: Mutex<usize>,
    changed: Condvar,
}

impl CallsOut {
    pub(crate) fn note(&self, out: usize) {
        *locked(&self.out) = out;
        self.changed.notify_all();
    }

    pub(crate) fn none(&self, most: Duration) -> bool {
        *awaited(&self.changed, locked(&self.out), most, |out| *out > 0) == 0
    }
}
