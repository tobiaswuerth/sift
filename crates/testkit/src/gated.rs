use std::sync::Arc;
use std::time::Duration;

use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listing, Source};

use crate::latch::Latch;
use crate::tree::Tree;

const LONGEST_HOLD: Duration = Duration::from_secs(20);

pub struct Gated {
    source: Arc<dyn Source>,
    held: String,
    opened: Latch,
}

impl Gated {
    #[must_use]
    pub fn holding(tree: Arc<Tree>, held: &str) -> Self {
        Self::over(tree, held)
    }

    #[must_use]
    pub fn over(source: Arc<dyn Source>, held: &str) -> Self {
        Self { source, held: held.to_owned(), opened: Latch::default() }
    }

    pub fn open(&self) {
        self.opened.release();
    }
}

impl Source for Gated {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.source.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if path == self.held {
            self.opened.closed_after(LONGEST_HOLD);
        }
        self.source.read(path, from, most)
    }
}
