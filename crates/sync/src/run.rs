use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_index::collection::Collection;
use sift_index::segment::Draft;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::manifest::Segment;

use crate::Plan;
use crate::source::Source;

pub(crate) struct Ready {
    pub(crate) entry: Entry,
    pub(crate) draft: Option<Draft>,
}

pub(crate) struct Sealed {
    pub(crate) segment: Segment,
    pub(crate) contents: Vec<ContentHash>,
}

#[derive(Default)]
pub(crate) struct Done {
    pub(crate) sealed: Vec<Sealed>,
    pub(crate) entries: Vec<Entry>,
    pub(crate) finals: Vec<Entry>,
}

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) ready: Vec<Ready>,
    pub(crate) rows: usize,
    pub(crate) bytes: u64,
}

#[derive(Default)]
pub(crate) struct Counts {
    pub(crate) unchanged: AtomicU64,
    pub(crate) skipped: AtomicU64,
    pub(crate) passages: AtomicU64,
}

/// A path listed twice in one run.
pub(crate) struct Again;

/// The most failed documents a report names; it counts them all.
const MOST_FAILED: usize = 100;

/// The documents that failed, the first by path kept with their reasons.
#[derive(Default)]
pub(crate) struct Failed {
    pub(crate) kept: BTreeSet<(String, String)>,
    pub(crate) count: u64,
}

pub(crate) struct Run {
    pub(crate) source: Arc<dyn Source>,
    pub(crate) collection: Arc<Collection>,
    pub(crate) before: Arc<Snapshot>,
    pub(crate) plan: Plan,
    pub(crate) pending: Mutex<Pending>,
    pub(crate) done: Mutex<Done>,
    pub(crate) counts: Counts,
    seen: Mutex<HashSet<u128>>,
    kept: Mutex<HashSet<String>>,
    claimed: Mutex<HashSet<ContentHash>>,
    failed: Mutex<Failed>,
    fault: Mutex<Option<Failure>>,
}

impl Run {
    pub(crate) fn new(source: Arc<dyn Source>, collection: Arc<Collection>, plan: Plan) -> Self {
        let before = collection.snapshot();
        Self {
            source,
            collection,
            before,
            plan,
            pending: Mutex::default(),
            done: Mutex::default(),
            counts: Counts::default(),
            seen: Mutex::default(),
            kept: Mutex::default(),
            claimed: Mutex::default(),
            failed: Mutex::default(),
            fault: Mutex::default(),
        }
    }

    /// Marks a path as listed in this run and gives its row before the run; `Err` when it was listed already.
    pub(crate) fn see(&self, path: &str) -> Result<Option<Entry>, Again> {
        if !locked(&self.seen).insert(ContentHash::of(path.as_bytes()).short()) {
            return Err(Again);
        }
        match self.before.catalog().get(self.collection.patient(), path) {
            Ok(entry) => Ok(entry),
            Err(failure) => {
                self.stop(failure);
                Ok(None)
            }
        }
    }

    pub(crate) fn keep_under(&self, prefix: &str) {
        locked(&self.kept).insert(prefix.to_owned());
    }

    pub(crate) fn unseen(&self) -> Result<Vec<Entry>, Failure> {
        let (seen, kept) = (locked(&self.seen), locked(&self.kept));
        let held = |path: &str| {
            let bounds = path.char_indices().filter(|(_, letter)| *letter == '/' || *letter == '#');
            let prefixes = bounds.filter_map(|(place, _)| path.get(..=place));
            // The empty prefix is the root folder's: kept when the root itself could not be listed.
            let kept_whole = std::iter::once("").chain(prefixes).any(|prefix| kept.contains(prefix));
            kept_whole || seen.contains(&ContentHash::of(path.as_bytes()).short())
        };
        let mut gone = Vec::new();
        self.before.catalog().scan(self.collection.patient(), "", &mut |entry| {
            if !held(&entry.path) {
                gone.push(Entry { path: entry.path, state: State::Gone });
            }
            true
        })?;
        Ok(gone)
    }

    pub(crate) fn claim(&self, content: &ContentHash) -> bool {
        self.before.place(content).is_none() && locked(&self.claimed).insert(*content)
    }

    pub(crate) fn note(&self, entry: Entry) {
        locked(&self.done).entries.push(entry);
    }

    pub(crate) fn fail(&self, path: String, reason: String) {
        let mut failed = locked(&self.failed);
        failed.count += 1;
        failed.kept.insert((path, reason));
        if failed.kept.len() > MOST_FAILED {
            failed.kept.pop_last();
        }
    }

    pub(crate) fn stop(&self, failure: Failure) {
        locked(&self.fault).get_or_insert(failure);
    }

    pub(crate) fn ended(&self) -> (Failed, Option<Failure>) {
        (std::mem::take(&mut *locked(&self.failed)), locked(&self.fault).take())
    }
}
