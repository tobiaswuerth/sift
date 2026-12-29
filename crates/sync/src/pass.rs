use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use std::time::Duration;

use sift_core::hash::checksum;
use sift_core::held::locked;
use sift_core::num::real;
use sift_core::time::Moment;
use sift_encode::{Encoder, WorkOwed, WorkerFault};
use sift_index::blanks::blank;
use sift_index::collection::Collection;
use sift_index::snapshot::Snapshot;
use sift_index::vectors::code;
use sift_store::failure::Failure;

use crate::lent::Lent;
use crate::losses::LossesTold;
use crate::naming::VectorlessNotes;
use crate::numberless::{MOST_NUMBERLESS, Numberless};
use crate::report::{AgentLosses, LostWork};

const ANOTHER_MODEL: &str = "its vectors come from another model: set that model again, or build the collection anew with `sift stop`, `sift remove` and `sift add`";

pub(crate) fn directed(vector: &[f32], width: usize) -> Option<Vec<u8>> {
    let codes: Vec<u8> = code(vector.get(..width).unwrap_or(vector)).into_iter().map(i8::cast_unsigned).collect();
    (!blank(&codes)).then_some(codes)
}

pub(crate) type Encoded = BTreeMap<u64, BTreeMap<u32, Vec<u8>>>;

#[derive(Default)]
struct RowsQueued {
    rows: u64,
    tokens: u64,
    since: Option<Moment>,
}

pub(crate) struct WorkTally {
    waiting: Mutex<RowsQueued>,
    by: u64,
}

impl WorkTally {
    pub(crate) fn queue(&self, tokens: u64, now: Moment) {
        let mut waiting = locked(&self.waiting);
        waiting.rows = waiting.rows.saturating_add(1);
        waiting.tokens = waiting.tokens.saturating_add(tokens);
        waiting.since.get_or_insert(now);
    }

    pub(crate) fn lease(&self, rows: u64, tokens: u64) {
        let mut waiting = locked(&self.waiting);
        waiting.rows = waiting.rows.saturating_sub(rows);
        waiting.tokens = waiting.tokens.saturating_sub(tokens);
        if waiting.rows == 0 {
            waiting.since = None;
        }
    }

    pub(crate) fn owed(&self, now: Moment) -> WorkOwed {
        let waiting = locked(&self.waiting);
        let worth = real(waiting.rows);
        WorkOwed {
            units: waiting.tokens,
            worth,
            head: if waiting.tokens == 0 { 0.0 } else { worth / real(waiting.tokens) },
            waited: waiting.since.map_or(Duration::ZERO, |since| now.since(since)),
            by: self.by,
        }
    }

    pub(crate) fn settled(&self) -> WorkOwed {
        WorkOwed { by: self.by, ..WorkOwed::default() }
    }
}

pub(crate) struct Pass {
    pub(crate) collection: Arc<Collection>,
    lent: Lent<dyn Encoder>,
    armed: AtomicBool,
    pub(crate) tally: WorkTally,
    donors: Mutex<Option<Arc<Snapshot>>>,
    pub(crate) done: Mutex<Encoded>,
    pub(crate) numberless: Mutex<Numberless>,
    pub(crate) naming: Mutex<VectorlessNotes>,
    pub(crate) failed: Mutex<Option<Stopped>>,
    life: AtomicU8,
    pub(crate) encoded: AtomicU64,
    restarts: AtomicU64,
    pub(crate) retaken: AtomicU64,
    pub(crate) losses: Mutex<LossesTold>,
    pub(crate) dimensions: Option<u32>,
}

#[derive(Clone, Copy)]
enum Life {
    Running,
    Stopped,
    Finished,
}

impl Life {
    const fn rank(self) -> u8 {
        match self {
            Self::Running => 0,
            Self::Stopped => 1,
            Self::Finished => 2,
        }
    }
}

pub(crate) struct Ending<'a> {
    pass: &'a Pass,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.pass.life.fetch_max(Life::Finished.rank(), Ordering::SeqCst);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    Unready(String),
    Model(WorkerFault),
    Store(Failure),
    Broken(String),
    Tried { fault: WorkerFault, tries: u32 },
    Lost(AgentLosses),
    Numberless,
}

impl fmt::Display for Stopped {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unready(reason) => shown.write_str(reason),
            Self::Model(fault) => fault.fmt(shown),
            Self::Store(failure) => failure.fmt(shown),
            Self::Broken(reason) => write!(shown, "the encoding stopped on an internal error: {reason}"),
            Self::Numberless => write!(
                shown,
                "the model gave no vector for more than {MOST_NUMBERLESS} passages, so none of them is left out: something is \
                 wrong with the model or with what it runs on; mend that, then sync again"
            ),
            Self::Tried { fault, tries } => write!(
                shown,
                "the model failed on the same batch {tries} times, though it was started anew in between: what is encoded is \
                 kept and the next sync goes on from there ({fault})"
            ),
            Self::Lost(losses) => write!(
                shown,
                "{}: what is encoded is kept and the next sync goes on from there",
                losses.over(LostWork::Passages)
            ),
        }
    }
}

pub(crate) fn kept_width(dimensions: Option<u32>, encoder: &dyn Encoder) -> u32 {
    let model = encoder.told().width;
    dimensions.map_or(model, |asked| asked.min(model))
}

impl Pass {
    pub(crate) fn admit(
        collection: &Arc<Collection>,
        lent: &Lent<dyn Encoder>,
        donors: &Arc<Snapshot>,
        dimensions: Option<u32>,
    ) -> Self {
        Self {
            collection: Arc::clone(collection),
            lent: lent.clone(),
            armed: AtomicBool::new(false),
            tally: WorkTally {
                waiting: Mutex::default(),
                by: checksum(collection.folder().as_os_str().as_encoded_bytes()),
            },
            donors: Mutex::new(Some(Arc::clone(donors))),
            done: Mutex::default(),
            numberless: Mutex::default(),
            naming: Mutex::default(),
            failed: Mutex::default(),
            life: AtomicU8::new(Life::Running.rank()),
            encoded: AtomicU64::new(0),
            restarts: AtomicU64::new(0),
            losses: Mutex::default(),
            retaken: AtomicU64::new(0),
            dimensions,
        }
    }

    pub(crate) fn arm(&self) {
        match self.fits(&self.lent.model) {
            Ok(()) => self.armed.store(true, Ordering::SeqCst),
            Err(why) => self.fail(Stopped::Store(why)),
        }
    }

    pub(crate) fn encoder(&self) -> Option<Arc<dyn Encoder>> {
        self.armed.load(Ordering::SeqCst).then(|| Arc::clone(&self.lent.model))
    }

    pub(crate) fn fits(&self, encoder: &Arc<dyn Encoder>) -> Result<(), Failure> {
        let refused = |reason: String| Failure::Refused { path: self.collection.folder().to_owned(), reason };
        let model = encoder.told();
        let donors = donors(self);
        if donors.manifest().encoder.is_some_and(|held| held != model.package) {
            return Err(refused(ANOTHER_MODEL.to_owned()));
        }
        if let Some(asked) = self.dimensions.filter(|asked| !(1..=model.width).contains(asked)) {
            let most = model.width;
            return Err(refused(format!(
                "the collection is set to keep {asked} dimensions of each vector, and the model gives {most}: set \
                 between 1 and {most}"
            )));
        }
        let width = kept_width(self.dimensions, encoder.as_ref());
        let files = donors.parts().iter().flat_map(|part| part.vectors.iter());
        let other = files.map(|vectors| vectors.width()).find(|held| *held != width);
        other.map_or(Ok(()), |held| {
            Err(refused(format!(
                "its vectors keep {held} dimensions and {width} are asked: remove the collection and add it anew \
                 with the dimensions it shall keep"
            )))
        })
    }

    pub(crate) fn fail(&self, why: Stopped) {
        locked(&self.failed).get_or_insert(why);
        self.abandon();
    }

    pub(crate) fn abandon(&self) {
        self.life.fetch_max(Life::Stopped.rank(), Ordering::SeqCst);
    }

    pub(crate) fn stopped(&self) -> bool {
        self.life.load(Ordering::SeqCst) >= Life::Stopped.rank()
    }

    pub(crate) fn count(&self) -> u64 {
        self.encoded.load(Ordering::SeqCst)
    }

    pub(crate) fn failed(&self) -> Option<Stopped> {
        locked(&self.failed).clone()
    }
}

pub(crate) fn count_restart(pass: &Pass) {
    pass.restarts.fetch_add(1, Ordering::SeqCst);
}

pub(crate) fn restarts(pass: &Pass) -> u64 {
    pass.restarts.load(Ordering::SeqCst)
}

pub(crate) fn finished(pass: &Pass) -> bool {
    pass.life.load(Ordering::SeqCst) >= Life::Finished.rank()
}

pub(crate) const fn ending(pass: &Pass) -> Ending<'_> {
    Ending { pass }
}

pub(crate) fn heed_recall(pass: &Pass) {
    if let Some(why) = pass.lent.recalled().filter(|_| !pass.stopped()) {
        pass.fail(Stopped::Unready(why));
    }
}

pub(crate) fn donors(pass: &Pass) -> Arc<Snapshot> {
    locked(&pass.donors).clone().unwrap_or_else(|| pass.collection.snapshot())
}

pub(crate) fn let_donors_go(pass: &Pass) {
    *locked(&pass.donors) = None;
}

pub(crate) fn unattached(pass: &Pass) -> Vec<u64> {
    let mut segments: Vec<u64> = locked(&pass.done).keys().copied().collect();
    segments.extend(locked(&pass.numberless).segments());
    segments
}

pub(crate) fn awaits_vectors(pass: &Pass, id: u64) -> bool {
    feeding(pass, id) || locked(&pass.numberless).segments().any(|segment| segment == id)
}

pub(crate) fn feeding(pass: &Pass, id: u64) -> bool {
    locked(&pass.done).contains_key(&id)
}

pub(crate) fn release(pass: &Pass, ids: &[u64]) {
    locked(&pass.done).retain(|held, _| !ids.contains(held));
}
