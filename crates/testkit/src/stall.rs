use std::time::Duration;

use crate::latch::Latch;

const LONGEST_STALL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Stall {
    met: Latch,
    over: Latch,
}

impl Stall {
    #[must_use]
    pub fn met(&self) -> bool {
        !self.met.closed_after(Duration::ZERO)
    }

    pub(crate) fn hold(&self) {
        self.met.release();
        self.over.closed_after(LONGEST_STALL);
    }

    pub fn end(&self) {
        self.over.release();
    }
}
