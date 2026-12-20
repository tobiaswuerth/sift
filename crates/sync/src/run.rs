use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::at;
use sift_index::collection::Collection;
use sift_index::lex::RULES;
use sift_index::segment::Derived;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::manifest::Segment;

use crate::merge::Fold;
use crate::plan::Plan;
use crate::report::Skipped;
use crate::source::Source;

pub(crate) struct Ready {
    pub(crate) entry: Entry,
    pub(crate) draft: Option<Derived>,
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
pub(crate) struct Tallies {
    pub(crate) unchanged: AtomicU64,
    pub(crate) skipped: AtomicU64,
    pub(crate) passages: AtomicU64,
}

const MOST_FAILED: usize = 100;

pub(crate) enum Sighting {
    Again,
    Missing,
    Found(Entry),
}

#[derive(Default)]
pub(crate) struct Failed {
    pub(crate) kept: BTreeSet<Skipped>,
    pub(crate) count: u64,
}

pub(crate) struct Ended {
    pub(crate) failed: Failed,
    pub(crate) fault: Option<Failure>,
}

#[derive(Default)]
pub(crate) struct Claims {
    held: Mutex<HashSet<ContentHash>>,
}

impl Claims {
    fn take(&self, content: &ContentHash, stored: impl FnOnce() -> Result<bool, Failure>) -> Result<bool, Failure> {
        let mut held = locked(&self.held);
        Ok(!held.contains(content) && !stored()? && held.insert(*content))
    }

    pub(crate) fn settle(&self, contents: &HashSet<ContentHash>) {
        locked(&self.held).retain(|content| !contents.contains(content));
    }
}

pub(crate) struct Run {
    pub(crate) source: Arc<dyn Source>,
    pub(crate) collection: Arc<Collection>,
    pub(crate) before: Arc<Snapshot>,
    pub(crate) rederiving: bool,
    pub(crate) losses: u64,
    pub(crate) plan: Plan,
    pub(crate) pending: Mutex<Pending>,
    pub(crate) done: Mutex<Done>,
    pub(crate) counts: Tallies,
    pub(crate) folding: Mutex<Vec<Fold>>,
    pub(crate) fixed: Mutex<HashSet<u64>>,
    pub(crate) folders: Mutex<HashSet<u128>>,
    pub(crate) records: Mutex<HashMap<u128, String>>,
    seen: Mutex<HashSet<u128>>,
    kept: Mutex<HashSet<String>>,
    pub(crate) claims: Claims,
    failed: Mutex<Failed>,
    fault: Mutex<Option<Failure>>,
}

impl Run {
    pub(crate) fn new(source: Arc<dyn Source>, collection: Arc<Collection>, plan: Plan) -> Self {
        let turn = collection.turn();
        let (before, losses) = (turn.snapshot(), turn.losses());
        drop(turn);
        let rederiving = before.manifest().lacking || before.parts().iter().any(|part| part.rules != RULES);
        Self {
            source,
            collection,
            before,
            rederiving,
            losses,
            plan,
            pending: Mutex::default(),
            done: Mutex::default(),
            counts: Tallies::default(),
            folding: Mutex::default(),
            fixed: Mutex::default(),
            folders: Mutex::default(),
            records: Mutex::default(),
            seen: Mutex::default(),
            kept: Mutex::default(),
            claims: Claims::default(),
            failed: Mutex::default(),
            fault: Mutex::default(),
        }
    }

    pub(crate) fn see(&self, path: &str) -> Sighting {
        if !locked(&self.seen).insert(ContentHash::of(path.as_bytes()).short()) {
            return Sighting::Again;
        }
        match self.before.catalog().get(self.collection.patient(), path) {
            Ok(Some(entry)) => Sighting::Found(entry),
            Ok(None) => Sighting::Missing,
            Err(failure) => {
                self.stop(failure);
                Sighting::Missing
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
        let claimed = self.claims.take(content, || {
            let (snapshot, io) = (self.collection.snapshot(), self.collection.patient());
            let places = snapshot.places(io, content)?.into_iter().rev();
            let held = places.filter_map(|seat| Some((snapshot.parts().get(at(seat.part))?, seat.content)));
            let Some((part, number)) = held.into_iter().find(|(part, _)| part.rules == RULES) else {
                return Ok(false);
            };
            if part.opened.rows.rows_of(io, number)?.any(|row| part.dead.contains(row)) {
                locked(&self.fixed).insert(part.opened.id);
            }
            Ok(true)
        });
        claimed.unwrap_or_else(|failure| {
            self.stop(failure);
            false
        })
    }

    pub(crate) fn note(&self, entry: Entry) {
        locked(&self.done).entries.push(entry);
    }

    pub(crate) fn fail(&self, path: String, reason: String) {
        let mut failed = locked(&self.failed);
        failed.count = failed.count.saturating_add(1);
        failed.kept.insert(Skipped { path, reason });
        if failed.kept.len() > MOST_FAILED {
            failed.kept.pop_last();
        }
    }

    pub(crate) fn stop(&self, failure: Failure) {
        locked(&self.fault).get_or_insert(failure);
    }

    pub(crate) fn stopped(&self) -> bool {
        locked(&self.fault).is_some()
    }

    pub(crate) fn ended(&self) -> Ended {
        Ended { failed: std::mem::take(&mut *locked(&self.failed)), fault: locked(&self.fault).take() }
    }
}
