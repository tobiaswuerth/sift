use std::path::Path;

use sift_core::num::wide;
use sift_core::time::Deadline;

use crate::cache::Cache;
use crate::failure::Failure;

pub const DRAFT: &str = "new";

pub trait Draft: Send {
    fn append(&mut self, bytes: &[u8]) -> Result<(), Failure>;
    fn seal(self: Box<Self>) -> Result<(), Failure>;
}

pub trait Space {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        Ok(u64::MAX)
    }

    fn kept(&self) -> Option<&dyn OpenFiles> {
        None
    }

    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        self.kept().map_or(Ok(u64::MAX), |kept| kept.changed(file))
    }
}

pub trait OpenFiles {
    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure>;
    fn remove_now(&self, path: &Path) -> Result<(), Failure>;
    fn changed(&self, path: &Path) -> Result<u64, Failure>;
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

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.list(folder)?;
        allow_missing(self.remove(folder))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
        let mut draft = self.create(path)?;
        draft.append(bytes)?;
        draft.seal()
    }
}

fn allow_missing(removed: Result<(), Failure>) -> Result<(), Failure> {
    match removed {
        Err(Failure::Missing(_)) => Ok(()),
        removed => removed,
    }
}

pub fn clear(files: &dyn Files, path: &Path) -> Result<(), Failure> {
    allow_missing(files.remove(path))
}

pub fn promote(files: &dyn Files, draft: &Path, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
    files.write(draft, bytes)?;
    files.rename(draft, path)?;
    files.settle(path.parent().unwrap_or(path))
}

pub fn replace(files: &dyn Files, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
    let draft = path.with_added_extension(DRAFT);
    clear(files, &draft)?;
    promote(files, &draft, path, bytes)
}

#[derive(Clone, Copy)]
pub struct Io<'a> {
    pub files: &'a dyn Files,
    pub cache: &'a Cache,
    pub deadline: Deadline,
}

impl Io<'_> {
    pub fn exact(&self, path: &Path, from: u64, length: u64) -> Result<Vec<u8>, Failure> {
        full(self.files.read(path, from, length, self.deadline)?, path, length)
    }

    pub fn lasting(&self, path: &Path, from: u64, length: u64) -> Result<Vec<u8>, Failure> {
        let Some(kept) = self.files.kept() else { return self.exact(path, from, length) };
        full(kept.read(path, from, length, self.deadline)?, path, length)
    }

    pub fn whole(&self, path: &Path) -> Result<Vec<u8>, Failure> {
        self.exact(path, 0, self.files.length(path)?)
    }
}

fn full(bytes: Vec<u8>, path: &Path, length: u64) -> Result<Vec<u8>, Failure> {
    if wide(bytes.len()) == length { Ok(bytes) } else { Err(Failure::Damaged(path.to_owned())) }
}
