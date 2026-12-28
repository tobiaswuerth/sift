use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_sync::lent::{Lent, Recall};

#[derive(Default)]
pub struct LineRecall {
    why: Mutex<Option<String>>,
    heeded: AtomicBool,
}

impl LineRecall {
    pub fn begin(&self, why: &str) {
        *locked(&self.why) = Some(why.to_owned());
    }

    pub fn end(&self) {
        *locked(&self.why) = None;
    }

    pub fn heeded(&self) -> bool {
        self.heeded.load(Ordering::SeqCst)
    }

    fn told(&self) -> Option<String> {
        let why = locked(&self.why).clone();
        self.heeded.fetch_or(why.is_some(), Ordering::SeqCst);
        why
    }
}

#[must_use]
pub fn recall_of(line: &Arc<LineRecall>) -> Arc<Recall> {
    let line = Arc::clone(line);
    Arc::new(move || line.told())
}

#[must_use]
pub fn lent_on<M: ?Sized>(line: &Arc<LineRecall>, model: Arc<M>) -> Lent<M> {
    Lent { model, recall: recall_of(line) }
}
