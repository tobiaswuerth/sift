use std::cmp::Reverse;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use sift_core::held::locked;

use crate::leaders::Leaders;

pub struct Bar {
    most: usize,
    height: AtomicU64,
    scores: Mutex<Leaders<Reverse<u64>>>,
}

impl Bar {
    #[must_use]
    pub const fn of(most: usize) -> Self {
        Self { most, height: AtomicU64::new(0.0_f64.to_bits()), scores: Mutex::new(Leaders::of(most)) }
    }

    pub(crate) const fn most(&self) -> usize {
        self.most
    }

    pub(crate) fn height(&self) -> f64 {
        f64::from_bits(self.height.load(Ordering::Relaxed))
    }

    pub(crate) fn raise(&self, found: &mut Vec<u64>) {
        let mut scores = locked(&self.scores);
        for score in found.drain(..) {
            scores.offer(Reverse(score));
        }
        if let Some(Reverse(last)) = scores.last() {
            self.height.store(*last, Ordering::Relaxed);
        }
    }
}
