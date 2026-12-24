use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::{far, wide};
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listed, Listing, Source};

#[derive(Clone)]
pub struct Leaf {
    bytes: Vec<u8>,
    changed: u64,
}

#[derive(Default)]
struct TreeState {
    files: BTreeMap<String, Leaf>,
    refused: BTreeSet<String>,
    breaking: BTreeSet<String>,
    clock: u64,
    reads: u64,
    stall: Duration,
}

#[derive(Default)]
pub struct Tree {
    state: Mutex<TreeState>,
}

impl Tree {
    pub fn put(&self, path: &str, text: &str) {
        let mut state = locked(&self.state);
        state.clock = state.clock.saturating_add(1);
        let changed = state.clock;
        state.files.insert(path.to_owned(), Leaf { bytes: text.as_bytes().to_vec(), changed });
    }

    pub fn touch(&self, path: &str) {
        let mut state = locked(&self.state);
        state.clock = state.clock.saturating_add(1);
        let changed = state.clock;
        if let Some(file) = state.files.get_mut(path) {
            file.changed = changed;
        }
    }

    pub fn remove(&self, path: &str) {
        locked(&self.state).files.remove(path);
    }

    pub fn exchange(&self, path: &str, other: Option<Leaf>) -> Option<Leaf> {
        let mut state = locked(&self.state);
        match other {
            Some(leaf) => state.files.insert(path.to_owned(), leaf),
            None => state.files.remove(path),
        }
    }

    pub fn refuse(&self, paths: &[&str]) {
        locked(&self.state).refused = paths.iter().map(|path| (*path).to_owned()).collect();
    }

    pub fn breaks(&self, paths: &[&str]) {
        locked(&self.state).breaking = paths.iter().map(|path| (*path).to_owned()).collect();
    }

    pub fn stall(&self, each: Duration) {
        locked(&self.state).stall = each;
    }

    #[must_use]
    pub fn reads(&self) -> u64 {
        locked(&self.state).reads
    }
}

fn refusal(path: &str) -> Failure {
    Failure::Refused { path: PathBuf::from(path), reason: "access is denied".to_owned() }
}

impl Source for Tree {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        let state = locked(&self.state);
        if state.refused.contains(folder) {
            return Err(refusal(folder));
        }
        let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
        let mut listing = Listing::default();
        let mut folders = BTreeSet::new();
        for (path, Leaf { bytes, changed }) in &state.files {
            match path.strip_prefix(&prefix).map(|rest| rest.split_once('/')) {
                Some(Some((sub, _))) => drop(folders.insert(sub.to_owned())),
                Some(None) => {
                    let name = path.strip_prefix(&prefix).unwrap_or(path).to_owned();
                    listing.files.push(Listed { name, size: wide(bytes.len()), changed: *changed });
                }
                None => {}
            }
        }
        listing.folders = folders.into_iter().collect();
        Ok(listing)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let mut state = locked(&self.state);
        if state.breaking.contains(path) {
            drop(state);
            std::panic::resume_unwind(Box::new(format!("the source broke reading {path}")));
        }
        if state.refused.contains(path) {
            return Err(refusal(path));
        }
        state.reads = state.reads.saturating_add(1);
        let stall = state.stall;
        let leaf = state.files.get(path).ok_or_else(|| Failure::Missing(PathBuf::from(path)))?;
        let stamp = Stamp { size: wide(leaf.bytes.len()), changed: leaf.changed };
        let rest = leaf.bytes.get(far(from)..).unwrap_or_default();
        let bytes = rest.get(..far(most).min(rest.len())).unwrap_or_default().to_vec();
        drop(state);
        std::thread::sleep(stall);
        Ok(Extract { bytes, stamp })
    }
}
