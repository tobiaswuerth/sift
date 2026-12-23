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
        for place in 0..MOST_AT_ONCE {
            let lock = match Lock::file(&staging.join(format!("{place}.lock"))) {
                Err(Failure::Owned(_)) => continue,
                taken => taken?,
            };
            let folder = staging.join(place.to_string());
            files.erase(&folder)?;
            return Ok(Self { files, folder, _lock: lock });
        }
        Err(PackFault::Crowded(staging.to_owned()))
    }

    pub(crate) fn run<T>(self, work: impl FnOnce(&Path) -> Result<T, PackFault>) -> Result<T, PackFault> {
        let done = work(&self.folder);
        let cleared = self.files.erase(&self.folder);
        let done = done?;
        cleared?;
        Ok(done)
    }
}
