use sift_store::failure::Failure;

pub(super) enum ReadingHalt {
    Store(Failure),
    Said(String),
}

impl From<Failure> for ReadingHalt {
    fn from(failure: Failure) -> Self {
        Self::Store(failure)
    }
}
