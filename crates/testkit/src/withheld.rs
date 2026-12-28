use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};

use crate::latch::Latch;
use crate::memory::Memory;

const LONGEST_WITHHELD: Duration = Duration::from_secs(30);

pub struct Withheld {
    pub inner: Arc<Memory>,
    pub name: &'static str,
    pub waiting: AtomicUsize,
    pub given: Latch,
}

impl Space for Withheld {
    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        self.inner.changed(file)
    }
}

impl Files for Withheld {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        if path.ends_with(self.name) {
            self.waiting.fetch_add(1, Ordering::SeqCst);
            self.given.closed_after(LONGEST_WITHHELD);
        }
        self.inner.length(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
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

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}
