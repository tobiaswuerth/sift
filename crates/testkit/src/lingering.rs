use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_encode::Running;
use sift_proto::message::{Model, ModelWork, Timing};

use crate::latch::Latch;

const LEAVE_WAIT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Leaving {
    begun: Latch,
    allowed: Latch,
    ended: AtomicBool,
}

impl Leaving {
    #[must_use]
    pub fn begun_within(&self, most: Duration) -> bool {
        !self.begun.closed_after(most)
    }

    pub fn allow(&self) {
        self.allowed.release();
    }

    #[must_use]
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

pub struct Lingering {
    model: Model,
    leaving: Arc<Leaving>,
}

impl Lingering {
    #[must_use]
    pub fn new(leaving: &Arc<Leaving>) -> Self {
        let model = Model {
            front: ContentHash::of(b"front"),
            weights: ContentHash::of(b"lingering"),
            width: 1,
            most_tokens: 1,
            most_rows: 1,
            work: ModelWork::Embeds,
            device: "none".to_owned(),
            timing: Timing::default(),
        };
        Self { model, leaving: Arc::clone(leaving) }
    }
}

impl Running for Lingering {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Drop for Lingering {
    fn drop(&mut self) {
        self.leaving.begun.release();
        let allowed = !self.leaving.allowed.closed_after(LEAVE_WAIT);
        self.leaving.ended.store(allowed, Ordering::SeqCst);
    }
}
