use std::sync::{Arc, Mutex};

use sift_core::held::locked;

use crate::session::Breakdown;

#[derive(Clone, Default)]
pub struct Plugged {
    done: Arc<Mutex<bool>>,
}

impl Plugged {
    pub fn once(&self, plug: impl FnOnce() -> Result<(), Breakdown>) -> Result<(), Breakdown> {
        let mut done = locked(&self.done);
        if !*done {
            plug()?;
            *done = true;
        }
        Ok(())
    }
}
