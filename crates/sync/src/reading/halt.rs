use sift_store::failure::Failure;

use crate::report::RecallCause;

pub(super) enum ReadingHalt {
    Store(Failure),
    Said(String),
    Recalled(RecallCause),
}

impl From<Failure> for ReadingHalt {
    fn from(failure: Failure) -> Self {
        Self::Store(failure)
    }
}
