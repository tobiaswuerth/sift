use std::fmt;
use std::sync::{Arc, Mutex};

use crate::held::locked;

const DROPPED: &str = "a helper dropped its part";

pub type Stint = Box<dyn FnOnce() + Send>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfinished {
    pub why: String,
}

impl fmt::Display for Unfinished {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the shared work was not finished: {}", self.why)
    }
}

impl std::error::Error for Unfinished {}

pub trait Helpers: Send + Sync {
    fn hands(&self) -> usize;

    fn share(&self, stints: Vec<Stint>) -> Result<(), Unfinished>;
}

pub struct Alone;

impl Helpers for Alone {
    fn hands(&self) -> usize {
        1
    }

    fn share(&self, stints: Vec<Stint>) -> Result<(), Unfinished> {
        for stint in stints {
            stint();
        }
        Ok(())
    }
}

pub fn shared<T: Send + 'static>(
    helpers: &dyn Helpers,
    jobs: Vec<Box<dyn FnOnce() -> T + Send>>,
) -> Result<Vec<T>, Unfinished> {
    let slots: Vec<Arc<Mutex<Option<T>>>> = jobs.iter().map(|_| Arc::default()).collect();
    let stints = jobs.into_iter().zip(&slots).map(|(job, slot)| -> Stint {
        let slot = Arc::clone(slot);
        Box::new(move || *locked(&slot) = Some(job()))
    });
    helpers.share(stints.collect())?;
    let done: Option<Vec<T>> = slots.iter().map(|slot| locked(slot).take()).collect();
    done.ok_or_else(|| Unfinished { why: DROPPED.to_owned() })
}
