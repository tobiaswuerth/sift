use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_sync::lent::{CalledBack, Lent, ReadingRecall, Recall};
use sift_sync::report::RecallCause;

use crate::clock::Occurrence;

#[derive(Default)]
pub struct LineRecall {
    why: Mutex<Option<String>>,
    heeded: AtomicBool,
    looks: AtomicUsize,
    before_a_look: Mutex<Option<Occurrence>>,
}

impl LineRecall {
    pub fn begin(&self, why: &str) {
        *locked(&self.why) = Some(why.to_owned());
    }

    pub fn before_a_look(&self, event: Occurrence) {
        *locked(&self.before_a_look) = Some(event);
    }

    pub fn end(&self) {
        *locked(&self.why) = None;
    }

    pub fn heeded(&self) -> bool {
        self.heeded.load(Ordering::SeqCst)
    }

    pub fn looks(&self) -> usize {
        self.looks.load(Ordering::SeqCst)
    }

    fn told(&self) -> Option<String> {
        let event = locked(&self.before_a_look).take();
        if let Some(event) = event {
            event();
        }
        self.looks.fetch_add(1, Ordering::SeqCst);
        let why = locked(&self.why).clone();
        self.heeded.fetch_or(why.is_some(), Ordering::SeqCst);
        why
    }
}

#[must_use]
pub fn recall_of(line: &Arc<LineRecall>) -> Arc<Recall> {
    let line = Arc::clone(line);
    Arc::new(move || line.told().map(|said| CalledBack { cause: RecallCause::Yielded, said }))
}

#[must_use]
pub fn reading_recall_of(line: &Arc<LineRecall>) -> Arc<ReadingRecall> {
    let line = Arc::clone(line);
    Arc::new(move || line.told().map(|_why| RecallCause::Yielded))
}

#[must_use]
pub fn lent_on<M: ?Sized>(line: &Arc<LineRecall>, model: Arc<M>) -> Lent<M> {
    Lent { model, recall: recall_of(line) }
}
