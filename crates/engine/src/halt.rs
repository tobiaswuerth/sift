use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};

#[derive(Default)]
pub struct Halt {
    asked: Mutex<bool>,
    changed: Condvar,
}

impl Halt {
    pub(crate) fn ask(&self) {
        *locked(&self.asked) = true;
        self.changed.notify_all();
    }

    #[must_use]
    pub fn asked(&self, span: Duration) -> bool {
        *awaited(&self.changed, locked(&self.asked), span, |asked| !*asked)
    }
}
