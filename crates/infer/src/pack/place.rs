use std::path::Path;

use sift_store::files::Files;

use crate::pack::PackFault;
use crate::places::{PlaceHeld, free_places};

pub(crate) struct PackingPlace<'a> {
    files: &'a dyn Files,
    place: PlaceHeld,
}

impl<'a> PackingPlace<'a> {
    pub(crate) fn begin(files: &'a dyn Files, staging: &Path) -> Result<Self, PackFault> {
        let mut in_the_way = None;
        for free in free_places(staging) {
            let place = free?;
            match files.erase(place.folder()) {
                Ok(()) => return Ok(Self { files, place }),
                Err(failure) => in_the_way = in_the_way.or(Some(failure)),
            }
        }
        Err(in_the_way.map_or_else(|| PackFault::Crowded(staging.to_owned()), PackFault::Unreadable))
    }

    pub(crate) fn run<T>(self, work: impl FnOnce(&Path) -> Result<T, PackFault>) -> Result<T, PackFault> {
        let done = work(self.place.folder());
        self.files.erase(self.place.folder()).ok();
        done
    }
}
