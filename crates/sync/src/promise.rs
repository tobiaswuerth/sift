use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_encode::Encoder;

const LOAN_NAP: Duration = Duration::from_millis(20);

pub enum Lent {
    Ready(Arc<dyn Encoder>),
    Loading,
    Failed(String),
}

pub trait Promised: Send + Sync {
    fn lent(&self, patience: Duration) -> Lent;

    fn recalled(&self) -> Option<String> {
        None
    }
}

struct AtHand {
    encoder: Arc<dyn Encoder>,
}

impl Promised for AtHand {
    fn lent(&self, _patience: Duration) -> Lent {
        Lent::Ready(Arc::clone(&self.encoder))
    }
}

#[must_use]
pub fn at_hand(encoder: Arc<dyn Encoder>) -> Arc<dyn Promised> {
    Arc::new(AtHand { encoder })
}

pub(crate) struct Loan {
    promised: Arc<dyn Promised>,
    held: Mutex<Option<Arc<dyn Encoder>>>,
    changed: Condvar,
}

impl Loan {
    pub(crate) fn of(promised: &Arc<dyn Promised>) -> Self {
        Self { promised: Arc::clone(promised), held: Mutex::default(), changed: Condvar::new() }
    }

    pub(crate) fn asked(&self, patience: Duration) -> Lent {
        self.promised.lent(patience)
    }

    pub(crate) fn recalled(&self) -> Option<String> {
        self.promised.recalled()
    }

    pub(crate) fn keep(&self, encoder: &Arc<dyn Encoder>) {
        *locked(&self.held) = Some(Arc::clone(encoder));
        self.changed.notify_all();
    }

    pub(crate) fn encoder(&self) -> Option<Arc<dyn Encoder>> {
        locked(&self.held).clone()
    }

    pub(crate) fn napped(&self) -> Option<Arc<dyn Encoder>> {
        awaited(&self.changed, locked(&self.held), LOAN_NAP, |held| held.is_none()).clone()
    }
}
