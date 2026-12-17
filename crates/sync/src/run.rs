use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

pub(crate) struct Run {
    pub(crate) source: Arc<dyn Source>,
    pub(crate) collection: Arc<Collection>,
    pub(crate) before: Arc<Snapshot>,
    pub(crate) plan: Plan,
    pub(crate) pending: Mutex<Pending>,
    pub(crate) done: Mutex<Done>,
    pub(crate) counts: Counts,
    seen: Vec<AtomicBool>,
    claimed: Mutex<HashSet<ContentHash>>,
    failed: Mutex<Vec<(String, String)>>,
    fault: Mutex<Option<Failure>>,
}

impl Run {
    pub(crate) fn new(source: Arc<dyn Source>, collection: Arc<Collection>, plan: Plan) -> Self {
        let before = collection.snapshot();
        let seen = before.catalog().iter().map(|_| AtomicBool::new(false)).collect();
        Self {
            source,
            collection,
            before,
            plan,
            pending: Mutex::default(),
            done: Mutex::default(),
            counts: Counts::default(),
            seen,
            claimed: Mutex::default(),
            failed: Mutex::default(),
            fault: Mutex::default(),
        }
    }

    pub(crate) fn see(&self, path: &str) -> Option<&Entry> {
        let place = self.before.position(path)?;
        self.seen.get(place)?.store(true, Ordering::Relaxed);
        self.before.catalog().get(place)
    }

    pub(crate) fn keep_under(&self, prefix: &str) {
        let catalog = self.before.catalog();
        let start = catalog.partition_point(|entry| entry.path.as_str() < prefix);
        let below = catalog.iter().zip(&self.seen).skip(start);
        let kept = below.take_while(|(entry, _)| entry.path.starts_with(prefix));
        kept.for_each(|(_, seen)| seen.store(true, Ordering::Relaxed));
    }

    pub(crate) fn unseen(&self) -> Vec<Entry> {
        let listed = self.before.catalog().iter().zip(&self.seen);
        let gone = listed.filter(|(_, seen)| !seen.load(Ordering::Relaxed));
        gone.map(|(entry, _)| Entry { path: entry.path.clone(), state: State::Gone }).collect()
    }

    pub(crate) fn claim(&self, content: &ContentHash) -> bool {
        self.before.place(content).is_none() && locked(&self.claimed).insert(*content)
    }

    pub(crate) fn note(&self, entry: Entry) {
        locked(&self.done).entries.push(entry);
    }

    pub(crate) fn fail(&self, path: String, reason: String) {
        locked(&self.failed).push((path, reason));
    }

    pub(crate) fn stop(&self, failure: Failure) {
        locked(&self.fault).get_or_insert(failure);
    }

    pub(crate) fn ended(&self) -> (Vec<(String, String)>, Option<Failure>) {
        let mut failed = std::mem::take(&mut *locked(&self.failed));
        failed.sort();
        (failed, locked(&self.fault).take())
    }
}
