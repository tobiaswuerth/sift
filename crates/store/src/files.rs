use std::path::Path;

use sift_core::num::wide;
use sift_core::time::Deadline;

use crate::cache::Cache;
use crate::failure::Failure;

pub trait Draft: Send {
    fn append(&mut self, bytes: &[u8]) -> Result<(), Failure>;
    fn seal(self: Box<Self>) -> Result<(), Failure>;
}

pub trait Space {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        Ok(u64::MAX)
    }
}

pub trait Files: Space + Send + Sync {
    fn length(&self, path: &Path) -> Result<u64, Failure>;
    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure>;
    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure>;
    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure>;
    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure>;
    fn remove(&self, path: &Path) -> Result<(), Failure>;
    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure>;
    fn settle(&self, folder: &Path) -> Result<(), Failure>;
    fn erase(&self, folder: &Path) -> Result<(), Failure>;

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
        let mut draft = self.create(path)?;
        draft.append(bytes)?;
        draft.seal()
    }
}

#[derive(Clone, Copy)]
pub struct Io<'a> {
    pub files: &'a dyn Files,
    pub cache: &'a Cache,
    pub deadline: Deadline,
}

impl Io<'_> {
    pub fn exact(&self, path: &Path, from: u64, length: u64) -> Result<Vec<u8>, Failure> {
        let bytes = self.files.read(path, from, length, self.deadline)?;
        if wide(bytes.len()) == length { Ok(bytes) } else { Err(Failure::Damaged(path.to_owned())) }
    }

    pub fn whole(&self, path: &Path) -> Result<Vec<u8>, Failure> {
        self.exact(path, 0, self.files.length(path)?)
    }
}
