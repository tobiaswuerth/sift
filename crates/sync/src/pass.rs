use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, WorkerFault};
use sift_index::blanks::blank;
use sift_index::collection::Collection;
use sift_index::snapshot::Snapshot;
use sift_index::vectors::code;
use sift_store::failure::Failure;

use crate::naming::VectorlessNotes;
use crate::numberless::{MOST_NUMBERLESS, Numberless};
use crate::promise::{Lent, Loan, Promised};

const ANOTHER_MODEL: &str = "its vectors come from another model: set that model again, or build the collection anew with `sift stop`, `sift remove` and `sift add`";

pub(crate) fn directed(vector: &[f32], width: usize) -> Option<Vec<u8>> {
    let codes: Vec<u8> = code(vector.get(..width).unwrap_or(vector)).into_iter().map(i8::cast_unsigned).collect();
    (!blank(&codes)).then_some(codes)
}

pub(crate) type Encoded = BTreeMap<u64, BTreeMap<u32, Vec<u8>>>;

pub(crate) struct Pass {
    pub(crate) collection: Arc<Collection>,
    pub(crate) loan: Loan<dyn Encoder>,
    pub(crate) donors: Arc<Snapshot>,
    pub(crate) done: Mutex<Encoded>,
    pub(crate) numberless: Mutex<Numberless>,
    pub(crate) naming: Mutex<VectorlessNotes>,
    pub(crate) failed: Mutex<Option<Stopped>>,
    life: AtomicU8,
    pub(crate) encoded: AtomicU64,
    restarts: AtomicU64,
    pub(crate) retaken: AtomicU64,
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
    Restless { fault: WorkerFault, ends: u64, batches: u64 },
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
            Self::Restless { fault, ends, batches } => write!(
                shown,
                "the model ended {ends} times within {batches} batches, though none of them failed for good: something is \
                 wrong with the model or with what it runs on; what is encoded is kept and the next sync goes on from \
                 there ({fault})"
            ),
        }
    }
}

impl Pass {
    pub(crate) fn admit(
        collection: &Arc<Collection>,
        promised: &Arc<dyn Promised<dyn Encoder>>,
        donors: &Arc<Snapshot>,
        dimensions: Option<u32>,
    ) -> Self {
        Self {
            collection: Arc::clone(collection),
            loan: Loan::of(promised),
            donors: Arc::clone(donors),
            done: Mutex::default(),
            numberless: Mutex::default(),
            naming: Mutex::default(),
            failed: Mutex::default(),
            life: AtomicU8::new(Life::Running.rank()),
            encoded: AtomicU64::new(0),
            restarts: AtomicU64::new(0),
            retaken: AtomicU64::new(0),
            dimensions,
        }
    }

    pub(crate) fn arm(&self, patience: Duration) -> Option<Arc<dyn Encoder>> {
        if !self.waiting() {
            return None;
        }
        let lent = match self.loan.asked(patience) {
            Lent::Ready(encoder) => self.fits(&encoder).map(|()| encoder).map_err(Stopped::Store),
            Lent::Failed(reason) => Err(Stopped::Unready(reason)),
            Lent::Loading => return None,
        };
        match lent {
            Ok(encoder) => {
                self.loan.keep(&encoder);
                Some(encoder)
            }
            Err(why) => {
                self.fail(why);
                None
            }
        }
    }

    pub(crate) fn waiting(&self) -> bool {
        !self.stopped() && self.loan.held().is_none()
    }

    pub(crate) fn fits(&self, encoder: &Arc<dyn Encoder>) -> Result<(), Failure> {
        let refused = |reason: String| Failure::Refused { path: self.collection.folder().to_owned(), reason };
        let model = encoder.model();
        if self.donors.manifest().encoder.is_some_and(|held| held != model.weights) {
            return Err(refused(ANOTHER_MODEL.to_owned()));
        }
        if let Some(asked) = self.dimensions.filter(|asked| !(1..=model.width).contains(asked)) {
            let most = model.width;
            return Err(refused(format!(
                "the collection is set to keep {asked} dimensions of each vector, and the model gives {most}: set \
                 between 1 and {most}"
            )));
        }
        let width = self.width(encoder.as_ref());
        let files = self.donors.parts().iter().flat_map(|part| part.vectors.iter());
        let other = files.map(|vectors| vectors.width()).find(|held| *held != width);
        other.map_or(Ok(()), |held| {
            Err(refused(format!(
                "its vectors keep {held} dimensions and {width} are asked: remove the collection and add it anew \
                 with the dimensions it shall keep"
            )))
        })
    }

    pub(crate) fn width(&self, encoder: &dyn Encoder) -> u32 {
        let model = encoder.model().width;
        self.dimensions.map_or(model, |asked| asked.min(model))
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
        locked(&self.failed).take()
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
    if let Some(why) = pass.loan.recalled().filter(|_| !pass.stopped()) {
        pass.fail(Stopped::Unready(why));
    }
}

pub(crate) fn held(pass: &Pass) -> Vec<u64> {
    let mut held: Vec<u64> = locked(&pass.done).keys().copied().collect();
    held.extend(locked(&pass.numberless).segments());
    held
}

pub(crate) fn holding(pass: &Pass, id: u64) -> bool {
    feeding(pass, id) || locked(&pass.numberless).segments().any(|segment| segment == id)
}

pub(crate) fn feeding(pass: &Pass, id: u64) -> bool {
    locked(&pass.done).contains_key(&id)
}

pub(crate) fn release(pass: &Pass, ids: &[u64]) {
    locked(&pass.done).retain(|held, _| !ids.contains(held));
}
