use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_convert::Converter;
use sift_core::held::{awaited, locked};
use sift_core::passages::Policy;
use sift_core::time::{Clock, Moment};
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::chain::StageReport;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;
use sift_sync::folder::Folder;
use sift_sync::meaning::encoded;
use sift_sync::merge::merges;
use sift_sync::{Plan, ROOMS, Report, sync};

use crate::call::Wait;
use crate::fault::Fault;
use crate::model::{MODEL_LOADING, ModelSlot};
use crate::reply::{SyncPhase, Synced};
use crate::starter::Starter;
const SEGMENT_ROWS: usize = 1 << 15;
const EVERY: Duration = Duration::from_secs(2);
const ATTACH: Duration = Duration::from_secs(30);

#[derive(Clone)]
struct Finished {
    round: u64,
    synced: Synced,
}

#[derive(Clone)]
struct SyncJob {
    round: u64,
    again: bool,
    started: Moment,
    synced: Synced,
    stages: Vec<StageReport>,
    last: Option<Finished>,
}

impl SyncJob {
    fn fresh(name: &str, round: u64, started: Moment, last: Option<Finished>) -> Self {
        let synced = Synced { name: name.to_owned(), ..Synced::default() };
        Self { round, again: false, started, synced, stages: Vec::new(), last }
    }

    fn shown(&self, round: u64, now: Moment) -> Synced {
        match &self.last {
            Some(last) if last.round >= round => last.synced.clone(),
            _ => Synced { elapsed_ms: millis(now.since(self.started)), ..self.synced.clone() },
        }
    }

    fn note_merge_failure(&mut self, failure: &Failure) {
        let note = format!("merging: {failure}");
        let answered = self.last.iter_mut().map(|last| &mut last.synced);
        for synced in std::iter::once(&mut self.synced).chain(answered) {
            synced.fault.get_or_insert_with(|| note.clone());
        }
    }

    fn behind(&self, round: u64, wanted: SyncPhase) -> bool {
        self.round < round || (self.round == round && self.synced.phase < wanted)
    }
}

fn millis(span: Duration) -> u64 {
    u64::try_from(span.as_millis()).unwrap_or(u64::MAX)
}

pub(crate) struct Order {
    pub(crate) name: String,
    pub(crate) collection: Arc<Collection>,
    pub(crate) folder: PathBuf,
    pub(crate) pool: Arc<Pool>,
    pub(crate) encoders: Option<Arc<ModelSlot<dyn Encoder>>>,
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
    clock: Arc<dyn Clock>,
    starter: Starter,
}

impl Jobs {
    pub(crate) fn new(clock: Arc<dyn Clock>, starter: Starter) -> Self {
        Self { held: Mutex::default(), changed: Condvar::new(), clock, starter }
    }

    pub(crate) fn start(self: &Arc<Self>, order: Order) -> Result<Started, Fault> {
        let mut held = locked(&self.held);
        let name = order.name.clone();
        let (round, last) = held.get(&name).map_or((1, None), |job| (job.round.saturating_add(1), job.last.clone()));
        if let Some(job) = held.get_mut(&name).filter(|job| job.synced.phase != SyncPhase::Done) {
            job.again = true;
            return Ok(Started { name, round });
        }
        let job = SyncJob::fresh(&name, round, self.clock.now(), last);
        let jobs = Arc::clone(self);
        (self.starter)(format!("sift-sync-{name}"), Box::new(move || Rounds { jobs: &jobs, order: &order }.run()))
            .map_err(|error| Fault::Failed(format!("no thread could be started for the sync: {error}")))?;
        held.insert(name.clone(), job);
        Ok(Started { name, round })
    }

    pub(crate) fn synced(&self, started: &[Started], wait: Wait, patience: Duration) -> Vec<Synced> {
        let wanted = match wait {
            Wait::Nothing => SyncPhase::Words,
            Wait::Words => SyncPhase::Meaning,
            Wait::Meaning => SyncPhase::Merging,
        };
        let pending = |held: &mut BTreeMap<String, SyncJob>| {
            started.iter().any(|started| held.get(&started.name).is_some_and(|job| job.behind(started.round, wanted)))
        };
        let held = awaited(&self.changed, locked(&self.held), patience, pending);
        let now = self.clock.now();
        started.iter().filter_map(|started| Some(held.get(&started.name)?.shown(started.round, now))).collect()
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

    fn update(&self, name: &str, change: impl FnOnce(&mut SyncJob)) {
        locked(&self.held).get_mut(name).map_or_default(change);
        self.changed.notify_all();
    }
}

struct Rounds<'a> {
    jobs: &'a Jobs,
    order: &'a Order,
}

impl Rounds<'_> {
    fn update(&self, change: impl FnOnce(&mut SyncJob)) {
        self.jobs.update(&self.order.name, change);
    }

    fn run(&self) {
        loop {
            self.round();
            let mut held = locked(&self.jobs.held);
            let Some(job) = held.get_mut(&self.order.name) else { break };
            let again = job.again;
            if again {
                *job = SyncJob::fresh(
                    &self.order.name,
                    job.round.saturating_add(1),
                    self.jobs.clock.now(),
                    job.last.take(),
                );
            } else {
                job.synced.phase = SyncPhase::Done;
            }
            drop(held);
            self.jobs.changed.notify_all();
            if !again {
                break;
            }
        }
    }

    fn round(&self) {
        let order = self.order;
        match self.words() {
            Ok(stages) => {
                if let Some(encoders) = &order.encoders {
                    self.meaning(stages, encoders);
                }
            }
            Err(failure) => {
                self.update(|job| job.synced.fault = Some(failure.to_string()));
                return self.answer();
            }
        }
        self.answer();
        if let Err(failure) = merges(&order.collection).and_then(|_| order.collection.files().sweep()) {
            self.update(|job| job.note_merge_failure(&failure));
        }
    }

    fn words(&self) -> Result<usize, Failure> {
        let order = self.order;
        let source = order.folder.to_string_lossy().into_owned();
        let plan = Plan {
            policy: Policy::STANDARD,
            segment_rows: SEGMENT_ROWS,
            every: EVERY,
            rooms: ROOMS,
            source,
            converter: Some(Arc::clone(&order.converter)),
        };
        let report = sync(&order.pool, &order.collection, Arc::new(Folder::new(order.folder.clone())), plan)?;
        let meant = order.encoders.is_some();
        self.update(|job| {
            count(&mut job.synced, &report);
            job.stages.clone_from(&report.stages);
            if meant {
                job.synced.phase = SyncPhase::Meaning;
            }
        });
        Ok(report.stages.len())
    }

    fn meaning(&self, words: usize, encoders: &Arc<ModelSlot<dyn Encoder>>) {
        let order = self.order;
        let staged = |job: &mut SyncJob, stages: Vec<StageReport>| {
            job.stages.truncate(words);
            job.stages.extend(stages);
        };
        let seen = |stages: Vec<StageReport>| self.update(|job| staged(job, stages));
        let meaning = encoders
            .loaded(MODEL_LOADING)
            .and_then(|encoder| encoded(&order.pool, &order.collection, &encoder, ATTACH, &seen).map_err(Fault::from));
        self.update(|job| match meaning {
            Ok(meaning) => {
                job.synced.encoded = meaning.encoded;
                job.synced.fault = meaning.failed.map(|why| format!("meaning: {why}"));
                staged(job, meaning.stages);
            }
            Err(fault) => job.synced.fault = Some(format!("meaning: {fault}")),
        });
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
}
