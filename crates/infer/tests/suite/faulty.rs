use std::path::Path;

use sift_core::time::Deadline;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};

const ENGINE_FILE: &str = "engine.plan";
const MARKER: &str = ".marker";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Length,
    Rename,
    Erase,
}

pub(crate) struct Faulty<'a> {
    pub(crate) inner: &'a Disk,
    pub(crate) refused: Step,
}

impl Faulty<'_> {
    fn denied(&self, step: Step, path: &Path) -> Result<(), Failure> {
        if self.refused == step { Err(Failure::Denied(path.to_owned())) } else { Ok(()) }
    }
}

impl Space for Faulty<'_> {}

impl Files for Faulty<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        if path.ends_with(ENGINE_FILE) {
            self.denied(Step::Length, path)?;
        }
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        if to.ends_with(ENGINE_FILE) {
            self.denied(Step::Rename, to)?;
        }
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

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        if folder.join(MARKER).exists() {
            self.denied(Step::Erase, folder)?;
        }
        self.inner.erase(folder)
    }
}
