use std::path::Path;
use std::sync::Arc;

use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};

use crate::memory::{Memory, room};

pub struct Spaced {
    pub inner: Arc<Memory>,
}

impl Space for Spaced {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        Ok(room(&self.inner.faults))
    }

    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        self.inner.changed(file)
    }
}

impl Files for Spaced {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}
