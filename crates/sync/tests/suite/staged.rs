use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listing, Source};
use sift_testkit::clock::Occurrence;
use sift_testkit::tree::Tree;

pub(crate) struct Staged {
    pub(crate) tree: Arc<Tree>,
    listings: Mutex<BTreeMap<String, Occurrence>>,
    readings: Mutex<BTreeMap<String, VecDeque<Occurrence>>>,
}

impl Staged {
    pub(crate) fn over(tree: &Arc<Tree>) -> Self {
        Self { tree: Arc::clone(tree), listings: Mutex::default(), readings: Mutex::default() }
    }

    pub(crate) fn before_listing(self, folder: &str, event: Occurrence) -> Self {
        locked(&self.listings).insert(folder.to_owned(), event);
        self
    }

    pub(crate) fn before_reading(self, path: &str, event: Occurrence) -> Self {
        locked(&self.readings).entry(path.to_owned()).or_default().push_back(event);
        self
    }
}

impl Source for Staged {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        let event = locked(&self.listings).remove(folder);
        if let Some(event) = event {
            event();
        }
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let event = locked(&self.readings).get_mut(path).and_then(VecDeque::pop_front);
        if let Some(event) = event {
            event();
        }
        self.tree.read(path, from, most)
    }

    fn local(&self, path: &str) -> Option<PathBuf> {
        self.tree.local(path)
    }
}
