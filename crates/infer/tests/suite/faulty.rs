use std::path::Path;

use sift_core::time::Deadline;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};

const ENGINE_FILE: &str = "engine.plan";
const PACKAGE_RECIPE: &str = "package.json";
const HALF_GRAPH: &str = "graphs.gpu/model.onnx";
const UNNAMED: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const STAGING: &str = ".staging";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Length,
    Rename,
    Settle,
    Erase,
    Install,
    Compare,
    Halved,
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

fn within(path: &Path, folder: &str) -> bool {
    path.iter().any(|part| part == folder)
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
        if path.ends_with(PACKAGE_RECIPE) && !within(path, STAGING) {
            self.denied(Step::Compare, path)?;
        }
        let read = self.inner.read(path, from, length, deadline)?;
        if self.refused == Step::Halved && path.ends_with(HALF_GRAPH) && !within(path, UNNAMED) {
            std::fs::write(path, b"damaged after it was checked").map_err(|_error| Failure::Denied(path.to_owned()))?;
        }
        Ok(read)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        if to.ends_with(ENGINE_FILE) {
            self.denied(Step::Rename, to)?;
        }
        if from.is_dir() && !within(to, STAGING) {
            self.denied(Step::Install, to)?;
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
        if folder.ends_with(ENGINE_FILE) {
            self.denied(Step::Settle, folder)?;
        }
        self.inner.settle(folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        if folder.exists() {
            self.denied(Step::Erase, folder)?;
        }
        self.inner.erase(folder)
    }
}
