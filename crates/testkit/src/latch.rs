use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};

#[derive(Default)]
pub struct Latch {
    open: Mutex<bool>,
    changed: Condvar,
}

impl Latch {
    pub fn release(&self) {
        *locked(&self.open) = true;
        self.changed.notify_all();
    }

    pub fn closed_after(&self, most: Duration) -> bool {
        !*awaited(&self.changed, locked(&self.open), most, |open| !*open)
    }
}
