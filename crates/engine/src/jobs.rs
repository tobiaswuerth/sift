use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_convert::Converter;
use sift_core::held::{awaited, locked};
use sift_core::passages::Policy;
use sift_core::time::{Clock, Moment, millis};
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::chain::StageReport;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;
use sift_sync::folder::Folder;
use sift_sync::merge::merges;
use sift_sync::promise::{Lent, Promised};
use sift_sync::{Heard, Plan, ROOMS, Report, SEGMENT_BYTES, watched};

use crate::call::Wait;
use crate::fault::Fault;
use crate::model::ModelSlot;
use crate::reply::{STOPPED_SYNC, SyncPhase, Synced};
use crate::starter::Starter;
const SEGMENT_ROWS: usize = 1 << 15;
const EVERY: Duration = Duration::from_secs(2);

#[derive(Clone)]
struct Finished {
    round: u64,
    synced: Synced,
}

const OVERTAKEN: &str = "another sync was asked for before the model was ready: that sync encodes";
const YIELDED: &str = "another sync was asked for: it encodes what is left";
const REPLACED: &str = "another model was set: sync again to encode with it";
pub(crate) const UNSET: &str = "no model is set any more: this sync encodes no further";
pub(crate) const REMOVED: &str = "its collection was removed: this sync encodes no further";
const YIELD_LOOK: Duration = Duration::from_millis(50);

pub(crate) enum Lending {
    Slot(Arc<ModelSlot<dyn Encoder>>),
    Gone(&'static str),
}

pub(crate) type Lender = Arc<dyn Fn() -> Lending + Send + Sync>;

struct Awaited {
    lender: Lender,
    jobs: Arc<Jobs>,
    name: String,
    lent: Mutex<Option<Arc<ModelSlot<dyn Encoder>>>>,
}

impl Promised<dyn Encoder> for Awaited {
    fn lent(&self, patience: Duration) -> Lent<dyn Encoder> {
        let slot = match (self.lender)() {
            Lending::Slot(slot) => slot,
            Lending::Gone(why) => return Lent::Failed(why.to_owned()),
        };
        let overtaken = self.jobs.asked_again(&self.name);
        match slot.awaited(if overtaken { Duration::ZERO } else { patience.min(YIELD_LOOK) }) {
            Some(Ok(encoder)) => {
                let note = slot.status().note().map(str::to_owned);
                self.jobs.update(&self.name, |job| job.synced.note = note);
                *locked(&self.lent) = Some(slot);
                Lent::Ready(encoder)
            }
            Some(Err(fault)) => Lent::Failed(fault.to_string()),
            None if overtaken => Lent::Failed(OVERTAKEN.to_owned()),
            None => Lent::Loading,
        }
    }

    fn recalled(&self) -> Option<String> {
        let why = match (self.lender)() {
            Lending::Gone(why) => Some(why),
            Lending::Slot(slot) if locked(&self.lent).as_ref().is_some_and(|lent| !Arc::ptr_eq(lent, &slot)) => {
                Some(REPLACED)
            }
            Lending::Slot(_) => self.jobs.asked_again(&self.name).then_some(YIELDED),
        };
        why.map(str::to_owned)
    }
}

#[derive(Clone)]
struct SyncJob {
    round: u64,
    again: Option<Order>,
    started: Moment,
    synced: Synced,
    words: bool,
    stages: Vec<StageReport>,
    last: Option<Finished>,
}

impl SyncJob {
    fn fresh(name: &str, round: u64, started: Moment, last: Option<Finished>) -> Self {
        let synced = Synced { name: name.to_owned(), ..Synced::default() };
        Self { round, again: None, started, synced, words: false, stages: Vec::new(), last }
    }

    fn shown(&self, round: u64, now: Moment) -> Synced {
        match &self.last {
            Some(last) if last.round >= round => last.synced.clone(),
            _ => Synced { elapsed_ms: millis(now.since(self.started)), ..self.synced.clone() },
        }
    }

    fn note_failure(&mut self, step: &str, failure: &Failure) {
        let note = format!("{step}: {failure}");
        let answered = self.last.iter_mut().map(|last| &mut last.synced);
        for synced in std::iter::once(&mut self.synced).chain(answered) {
            synced.fault = Some(synced.fault.take().map_or_else(|| note.clone(), |fault| format!("{fault}; {note}")));
        }
    }

    fn behind(&self, round: u64, wait: Wait) -> bool {
        self.round < round
            || (self.round == round
                && match wait {
                    Wait::Nothing => false,
                    Wait::Words => {
                        self.synced.phase != SyncPhase::Done && (!self.words || self.synced.phase < SyncPhase::Meaning)
                    }
                    Wait::Meaning => self.synced.phase < SyncPhase::Merging,
                })
    }
}

#[derive(Clone)]
pub(crate) struct Order {
    pub(crate) name: String,
    pub(crate) collection: Arc<Collection>,
    pub(crate) folder: PathBuf,
    pub(crate) dimensions: Option<u32>,
    pub(crate) pool: Arc<Pool>,
    pub(crate) encoders: Option<Lender>,
    pub(crate) converter: Arc<dyn Converter>,
}

pub(crate) struct Started {
    pub(crate) name: String,
    pub(crate) round: u64,
}

#[derive(Default)]
pub(crate) struct Progress {
    pub(crate) stages: Vec<StageReport>,
    pub(crate) last: Option<Synced>,
}

pub(crate) struct Jobs {
    held: Mutex<BTreeMap<String, SyncJob>>,
    changed: Condvar,
    stopped: AtomicBool,
    clock: Arc<dyn Clock>,
    starter: Starter,
}

impl Jobs {
    pub(crate) fn new(clock: Arc<dyn Clock>, starter: Starter) -> Self {
        Self { held: Mutex::default(), changed: Condvar::new(), stopped: AtomicBool::new(false), clock, starter }
    }

    pub(crate) fn stop(&self) {
        let held = locked(&self.held);
        self.stopped.store(true, Ordering::SeqCst);
        drop(held);
        self.changed.notify_all();
    }

    pub(crate) fn start(self: &Arc<Self>, order: Order) -> Result<Started, Fault> {
        let mut held = locked(&self.held);
        let name = order.name.clone();
        let (round, last) = held.get(&name).map_or((1, None), |job| (job.round.saturating_add(1), job.last.clone()));
        if let Some(job) = held.get_mut(&name).filter(|job| job.synced.phase != SyncPhase::Done) {
            job.again = Some(order);
            return Ok(Started { name, round });
        }
        let job = SyncJob::fresh(&name, round, self.clock.now(), last);
        let jobs = Arc::clone(self);
        (self.starter)(format!("sift-sync-{name}"), Box::new(move || Rounds { jobs: &jobs, order }.run()))
            .map_err(|error| Fault::Failed(format!("no thread could be started for the sync: {error}")))?;
        held.insert(name.clone(), job);
        Ok(Started { name, round })
    }

    pub(crate) fn synced(&self, started: &[Started], wait: Wait, patience: Duration) -> Vec<Synced> {
        let stopped = || self.stopped.load(Ordering::SeqCst);
        let behind = |held: &BTreeMap<String, SyncJob>, one: &Started| {
            held.get(&one.name).is_some_and(|job| job.behind(one.round, wait))
        };
        let pending = |held: &mut BTreeMap<String, SyncJob>| !stopped() && started.iter().any(|one| behind(held, one));
        let held = awaited(&self.changed, locked(&self.held), patience, pending);
        let now = self.clock.now();
        let shown = |one: &Started| {
            let synced = held.get(&one.name)?.shown(one.round, now);
            let cut = stopped() && behind(&held, one);
            Some(if cut { synced.cut(STOPPED_SYNC) } else { synced })
        };
        started.iter().filter_map(shown).collect()
    }

    pub(crate) fn running(&self) -> bool {
        locked(&self.held).values().any(|job| job.synced.phase != SyncPhase::Done)
    }

    pub(crate) fn phase(&self, name: &str) -> Option<SyncPhase> {
        locked(&self.held).get(name).map(|job| job.synced.phase).filter(|phase| *phase != SyncPhase::Done)
    }

    pub(crate) fn progress(&self, name: &str) -> Progress {
        let held = locked(&self.held);
        held.get(name).map_or_else(Progress::default, |job| Progress {
            stages: job.stages.clone(),
            last: job.last.as_ref().map(|last| last.synced.clone()),
        })
    }

    fn asked_again(&self, name: &str) -> bool {
        locked(&self.held).get(name).is_some_and(|job| job.again.is_some())
    }

    fn update(&self, name: &str, change: impl FnOnce(&mut SyncJob)) {
        locked(&self.held).get_mut(name).map_or_default(change);
        self.changed.notify_all();
    }
}

struct Rounds<'a> {
    jobs: &'a Arc<Jobs>,
    order: Order,
}

impl Rounds<'_> {
    fn update(&self, change: impl FnOnce(&mut SyncJob)) {
        self.jobs.update(&self.order.name, change);
    }

    fn run(mut self) {
        loop {
            self.round();
            let Some(next) = self.followed() else { break };
            self.order = next;
        }
    }

    fn followed(&self) -> Option<Order> {
        let mut held = locked(&self.jobs.held);
        let job = held.get_mut(&self.order.name)?;
        let next = job.again.take();
        if next.is_some() {
            let (round, now) = (job.round.saturating_add(1), self.jobs.clock.now());
            *job = SyncJob::fresh(&self.order.name, round, now, job.last.take());
        } else {
            job.synced.phase = SyncPhase::Done;
        }
        drop(held);
        self.jobs.changed.notify_all();
        next
    }

    fn round(&self) {
        let order = &self.order;
        let promised = order.encoders.clone().map(|lender| {
            let (jobs, name) = (Arc::clone(self.jobs), order.name.clone());
            let awaited: Arc<dyn Promised<dyn Encoder>> =
                Arc::new(Awaited { lender, jobs, name, lent: Mutex::default() });
            awaited
        });
        let source = order.folder.to_string_lossy().into_owned();
        let plan = Plan {
            policy: Policy::STANDARD,
            segment_rows: SEGMENT_ROWS,
            segment_bytes: SEGMENT_BYTES,
            every: EVERY,
            rooms: ROOMS,
            source,
            converter: Some(Arc::clone(&order.converter)),
            encoder: promised,
            dimensions: order.dimensions,
        };
        let hear = |heard: Heard| self.hear(heard);
        let folder = Folder::new(order.folder.clone());
        let ended = watched(&order.pool, &order.collection, Arc::new(folder), plan, &hear);
        let failed = ended.is_err();
        self.update(|job| match ended {
            Ok(report) => apply(job, &report),
            Err(failure) => job.synced.fault = Some(failure.to_string()),
        });
        self.answer();
        let (step, merged) = if failed { ("clearing", Ok(0)) } else { ("merging", merges(&order.collection)) };
        let cleared = order.collection.files().clear();
        if let Err(failure) = merged.and(cleared) {
            self.update(|job| job.note_failure(step, &failure));
        }
    }

    fn hear(&self, heard: Heard) {
        match heard {
            Heard::Words(report) => self.update(|job| {
                count(&mut job.synced, &report);
                job.stages.clone_from(&report.stages);
                job.words = true;
                if self.order.encoders.is_some() {
                    job.synced.phase = SyncPhase::Meaning;
                }
            }),
            Heard::Stages(stages) => self.update(|job| job.stages.clone_from(&stages)),
        }
    }

    fn answer(&self) {
        let now = self.jobs.clock.now();
        self.update(|job| {
            job.synced.phase = SyncPhase::Merging;
            let elapsed_ms = millis(now.since(job.started));
            let synced = Synced { elapsed_ms, phase: SyncPhase::Done, ..job.synced.clone() };
            job.last = Some(Finished { round: job.round, synced });
        });
    }
}

fn apply(job: &mut SyncJob, report: &Report) {
    count(&mut job.synced, report);
    job.synced.encoded = report.encoded;
    job.synced.restarts = report.restarts;
    job.synced.numberless = report.numberless;
    job.synced.numberless_files.clone_from(&report.numberless_files);
    job.stages.clone_from(&report.stages);
    if let Some(why) = &report.meaning {
        job.synced.fault = Some(format!("meaning: {why}"));
    }
}

fn count(synced: &mut Synced, report: &Report) {
    synced.added = report.added;
    synced.changed = report.changed;
    synced.removed = report.removed;
    synced.unchanged = report.unchanged;
    synced.skipped = report.skipped;
    synced.skipped_files.clone_from(&report.skipped_files);
    synced.passages = report.passages;
    synced.failed.clone_from(&report.failed);
    synced.failures = report.failures;
    synced.lost.clone_from(&report.lost);
    synced.losses = report.losses;
    synced.dropped = report.dropped;
    synced.dropped_fields.clone_from(&report.dropped_fields);
    synced.long_files.clone_from(&report.long_files);
}
