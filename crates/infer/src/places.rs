use std::path::{Path, PathBuf};

use sift_store::failure::Failure;
use sift_store::lock::Lock;

pub(crate) const MOST_AT_ONCE: usize = 16;

pub struct PlaceHeld {
    folder: PathBuf,
    _lock: Lock,
}

impl PlaceHeld {
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

pub(crate) fn free_places(folder: &Path) -> impl Iterator<Item = Result<PlaceHeld, Failure>> {
    (0..MOST_AT_ONCE).filter_map(move |place| match Lock::file(&folder.join(format!("{place}.lock"))) {
        Err(Failure::Owned(_)) => None,
        taken => Some(taken.map(|lock| PlaceHeld { folder: folder.join(place.to_string()), _lock: lock })),
    })
}

pub fn first_free(folder: &Path) -> Result<PlaceHeld, Failure> {
    free_places(folder).next().unwrap_or_else(|| Err(Failure::Owned(folder.to_owned())))
}
