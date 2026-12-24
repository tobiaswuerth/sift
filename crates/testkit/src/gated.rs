use std::sync::Arc;
use std::time::Duration;

use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listing, Source};

use crate::latch::Latch;
use crate::tree::Tree;

const LONGEST_HOLD: Duration = Duration::from_secs(20);

pub struct Gated {
    tree: Arc<Tree>,
    held: String,
    opened: Latch,
}

impl Gated {
    #[must_use]
    pub fn holding(tree: Arc<Tree>, held: &str) -> Self {
        Self { tree, held: held.to_owned(), opened: Latch::default() }
    }

    pub fn open(&self) {
        self.opened.release();
    }
}

impl Source for Gated {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if path == self.held {
            self.opened.closed_after(LONGEST_HOLD);
        }
        self.tree.read(path, from, most)
    }
}
