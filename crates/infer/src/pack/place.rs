use std::path::{Path, PathBuf};

use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::lock::Lock;

use crate::pack::PackFault;

pub(crate) const MOST_AT_ONCE: usize = 16;

pub(crate) struct PackingPlace<'a> {
    files: &'a dyn Files,
    folder: PathBuf,
    _lock: Lock,
}

impl<'a> PackingPlace<'a> {
    pub(crate) fn begin(files: &'a dyn Files, staging: &Path) -> Result<Self, PackFault> {
        let mut in_the_way = None;
        for place in 0..MOST_AT_ONCE {
            let lock = match Lock::file(&staging.join(format!("{place}.lock"))) {
                Err(Failure::Owned(_)) => continue,
                taken => taken?,
            };
            let folder = staging.join(place.to_string());
            match files.erase(&folder) {
                Ok(()) => return Ok(Self { files, folder, _lock: lock }),
                Err(failure) => in_the_way = in_the_way.or(Some(failure)),
            }
        }
        Err(in_the_way.map_or_else(|| PackFault::Crowded(staging.to_owned()), PackFault::Unreadable))
    }

    pub(crate) fn run<T>(self, work: impl FnOnce(&Path) -> Result<T, PackFault>) -> Result<T, PackFault> {
        let done = work(&self.folder);
        self.files.erase(&self.folder).ok();
        done
    }
}
