use std::sync::{Arc, Mutex};

use sift_core::held::locked;

use crate::session::Breakdown;

#[derive(Clone, Default)]
pub struct MadeOnce<T> {
    held: Arc<Mutex<Option<T>>>,
}

pub type Plugged = MadeOnce<()>;

impl<T: Copy> MadeOnce<T> {
    pub fn once(&self, make: impl FnOnce() -> Result<T, Breakdown>) -> Result<T, Breakdown> {
        let mut held = locked(&self.held);
        if let Some(known) = *held {
            return Ok(known);
        }
        let fresh = make()?;
        *held = Some(fresh);
        Ok(fresh)
    }
}
