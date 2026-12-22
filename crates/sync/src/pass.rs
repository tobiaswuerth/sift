use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::{at, thin, wide};
use sift_encode::{Encoder, WorkerFault};
use sift_index::collection::Collection;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::vectors::{Extent, coded};
use sift_sched::chain::Chain;
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, vector_name};

use crate::work::{Chunk, Work};

const UNIT_ROWS: u32 = 256;

pub(crate) struct Stored {
    pub(crate) signs: Vec<u8>,
    pub(crate) codes: Vec<u8>,
}

pub(crate) type Encoded = BTreeMap<u64, BTreeMap<u32, Stored>>;

pub(crate) struct Pass {
    pub(crate) collection: Arc<Collection>,
    pub(crate) encoder: Arc<dyn Encoder>,
    pub(crate) donors: Arc<Snapshot>,
    pub(crate) done: Mutex<Encoded>,
    pub(crate) failed: Mutex<Option<Stopped>>,
    pub(crate) stop: AtomicBool,
    pub(crate) finished: AtomicBool,
    pub(crate) encoded: AtomicU64,
    pub(crate) first: usize,
    pub(crate) whole: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    Model(WorkerFault),
    Store(Failure),
    Broken(String),
}

impl fmt::Display for Stopped {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(fault) => fault.fmt(shown),
            Self::Store(failure) => failure.fmt(shown),
            Self::Broken(reason) => write!(shown, "the encoding stopped on an internal error: {reason}"),
        }
    }
}

impl Pass {
    pub(crate) fn admit(
        collection: &Arc<Collection>,
        encoder: &Arc<dyn Encoder>,
        donors: &Arc<Snapshot>,
        first: usize,
    ) -> Result<Self, Failure> {
        let key = encoder.model().weights;
        if donors.manifest().encoder.is_some_and(|held| held != key) {
            let reason = "its vectors come from another model: sync with that model, or into a new store".to_owned();
            return Err(Failure::Refused { path: collection.folder().to_owned(), reason });
        }
        Ok(Self {
            collection: Arc::clone(collection),
            encoder: Arc::clone(encoder),
            donors: Arc::clone(donors),
            done: Mutex::default(),
            failed: Mutex::default(),
            stop: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            encoded: AtomicU64::new(0),
            first,
            whole: false,
        })
    }

    pub(crate) fn fail(&self, why: Stopped) {
        locked(&self.failed).get_or_insert(why);
        self.stop.store(true, Ordering::SeqCst);
    }

    pub(crate) fn abandon(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    pub(crate) fn finish(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.finished.store(true, Ordering::SeqCst);
    }

    pub(crate) fn count(&self) -> u64 {
        self.encoded.load(Ordering::SeqCst)
    }

    pub(crate) fn failed(&self) -> Option<Stopped> {
        locked(&self.failed).take()
    }

    pub(crate) fn feed(&self, chain: &Arc<Chain<Work>>, snapshot: &Snapshot) {
        let parts: Vec<&Part> =
            snapshot.parts().iter().filter(|part| covered(&part.vectors) < part.opened.rows.count()).collect();
        prepare(&self.done, &parts);
        feeds(chain, self.first, parts);
    }

    pub(crate) fn feed_new(&self, chain: &Arc<Chain<Work>>, snapshot: &Snapshot, ids: &[u64]) {
        if ids.is_empty() {
            return;
        }
        let parts: Vec<&Part> = snapshot
            .parts()
            .iter()
            .filter(|part| ids.contains(&part.opened.id) && covered(&part.vectors) < part.opened.rows.count())
            .collect();
        prepare(&self.done, &parts);
        feeds(chain, self.first, parts);
    }

    pub(crate) fn attach(&self) -> Result<Vec<u64>, Failure> {
        let turn = self.collection.turn();
        let before = turn.snapshot();
        let mut manifest = before.manifest().clone();
        let mut done = locked(&self.done);
        let width = self.encoder.model().width;
        let (mut added, mut complete) = (0_u64, Vec::new());
        for (part, segment) in before.parts().iter().zip(&mut manifest.segments) {
            let first = covered(&part.vectors);
            let Some(waiting) = done.get_mut(&segment.id) else { continue };
            let ready: Vec<Stored> = (first..segment.rows).map_while(|row| waiting.remove(&row)).collect();
            if ready.is_empty() {
                continue;
            }
            let rows = thin(ready.len());
            let id = self.collection.fresh();
            let signs: Vec<u8> = ready.iter().flat_map(|stored| stored.signs.iter().copied()).collect();
            let codes: Vec<u8> = ready.iter().flat_map(|stored| stored.codes.iter().copied()).collect();
            let file = coded(Extent { first, rows, width }, &signs, &codes);
            let imprint = self.collection.files().place(&vector_name(segment.id, id), &file)?;
            segment.parts.push(Attached { id, first, rows, imprint });
            added = added.saturating_add(wide(ready.len()));
            if first.saturating_add(rows) == segment.rows {
                complete.push(segment.id);
            }
        }
        drop(done);
        if added > 0 {
            manifest.encoder = Some(self.encoder.model().weights);
            turn.publish(manifest)?;
            self.encoded.fetch_add(added, Ordering::SeqCst);
        }
        Ok(complete)
    }
}

fn prepare(done: &Mutex<Encoded>, parts: &[&Part]) {
    let mut done = locked(done);
    for part in parts {
        done.entry(part.opened.id).or_default();
    }
}

fn feeds(chain: &Arc<Chain<Work>>, place: usize, mut parts: Vec<&Part>) {
    parts.sort_by_key(|part| part.opened.rows.count());
    for part in parts {
        let rows = part.opened.rows.count();
        for first in (covered(&part.vectors)..rows).step_by(at(UNIT_ROWS)) {
            let segment = Arc::clone(&part.opened);
            let count = UNIT_ROWS.min(rows.saturating_sub(first));
            let chunk = Chunk { segment, first, count, rows: Vec::new(), texts: Vec::new(), ids: Vec::new() };
            chain.feed(place, Work::Chunk(chunk), 1);
        }
    }
}

pub(crate) fn held(pass: &Pass) -> Vec<u64> {
    locked(&pass.done).keys().copied().collect()
}

pub(crate) fn holding(pass: &Pass, id: u64) -> bool {
    locked(&pass.done).contains_key(&id)
}

pub(crate) fn hold(pass: &Pass, id: u64) {
    locked(&pass.done).entry(id).or_default();
}

pub(crate) fn release(pass: &Pass, ids: &[u64]) {
    locked(&pass.done).retain(|held, _| !ids.contains(held));
}
