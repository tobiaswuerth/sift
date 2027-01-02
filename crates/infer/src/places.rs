use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_model::engines::prepared_place;
use sift_store::failure::Failure;
use sift_store::lock::Lock;

pub(crate) const MOST_AT_ONCE: usize = 16;

#[derive(Clone)]
pub struct PlaceHeld {
    folder: PathBuf,
    _lock: Arc<Lock>,
}

impl PlaceHeld {
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

fn taken(place: PathBuf) -> Option<Result<PlaceHeld, Failure>> {
    match Lock::file(&place.with_added_extension("lock")) {
        Err(Failure::Owned(_)) => None,
        taken => Some(taken.map(|lock| PlaceHeld { folder: place, _lock: Arc::new(lock) })),
    }
}

fn places(folder: &Path) -> impl Iterator<Item = PathBuf> {
    (0..MOST_AT_ONCE).map(|place| prepared_place(folder, place))
}

pub(crate) fn free_places(folder: &Path) -> impl Iterator<Item = Result<PlaceHeld, Failure>> {
    places(folder).filter_map(taken)
}

pub fn first_free(asked: &Path) -> Result<PlaceHeld, Failure> {
    let others = asked.parent().into_iter().flat_map(places);
    let mut free = std::iter::once(asked.to_owned()).chain(others).filter_map(taken);
    free.next().unwrap_or_else(|| Err(Failure::Owned(asked.to_owned())))
}
