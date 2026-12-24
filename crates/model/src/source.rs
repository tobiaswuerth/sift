use std::path::Path;

use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::reading::within;
use crate::unfit::Unfit;

pub(crate) const MOST_SETTINGS: u64 = 1 << 20;

pub(crate) struct ModelFolder<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) folder: &'a Path,
    pub(crate) deadline: Deadline,
}

impl ModelFolder<'_> {
    pub(crate) fn read(&self, name: &'static str, most: u64) -> Result<Vec<u8>, Unfit> {
        let held = within(self.files, &self.folder.join(name), most, self.deadline)?;
        held.ok_or_else(|| Unfit::Setting { name, what: format!("is larger than {} MiB", most >> 20) })
    }

    pub(crate) fn optional(&self, name: &'static str) -> Result<Option<Vec<u8>>, Unfit> {
        match self.read(name, MOST_SETTINGS) {
            Err(Unfit::Unreadable(Failure::Missing(_))) => Ok(None),
            other => other.map(Some),
        }
    }
}
