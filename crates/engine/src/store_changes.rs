use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, OpenFiles, Space};

#[derive(Clone, Default)]
pub(crate) struct StoreChanges {
    made: Arc<AtomicU64>,
}

pub(crate) struct FilesCounted {
    pub(crate) files: Arc<dyn Files>,
    pub(crate) changes: StoreChanges,
}

struct DraftCounted {
    draft: Box<dyn Draft>,
    changes: StoreChanges,
}

impl StoreChanges {
    pub(crate) fn made(&self) -> u64 {
        self.made.load(Ordering::SeqCst)
    }

    fn noted<T>(&self, changed: Result<T, Failure>) -> Result<T, Failure> {
        if changed.is_ok() {
            self.made.fetch_add(1, Ordering::SeqCst);
        }
        changed
    }
}

impl Draft for DraftCounted {
    fn append(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        self.changes.noted(self.draft.append(bytes))
    }

    fn seal(self: Box<Self>) -> Result<(), Failure> {
        self.changes.noted(self.draft.seal())
    }
}

impl Space for FilesCounted {
    fn free(&self, folder: &Path) -> Result<u64, Failure> {
        self.files.free(folder)
    }

    fn kept(&self) -> Option<&dyn OpenFiles> {
        self.files.kept()
    }
}

impl Files for FilesCounted {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.files.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        let draft = self.changes.noted(self.files.create(path))?;
        Ok(Box::new(DraftCounted { draft, changes: self.changes.clone() }))
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.files.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.changes.noted(self.files.rename(from, to))
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.changes.noted(self.files.link(from, to))
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.changes.noted(self.files.remove(path))
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.files.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.changes.noted(self.files.settle(folder))
    }
}
