use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::passages::Policy;
use sift_core::time::Moment;
use sift_index::collection::Collection;
use sift_sched::chain::Report as Stage;
use sift_sched::pool::{Pool, spawned};
use sift_sync::folder::Folder;
use sift_sync::meaning::encoded;
use sift_sync::merge::merges;
use sift_sync::{Plan, ROOMS, Report, sync};

use crate::call::Wait;
use crate::models::Models;
use crate::reply::Synced;

const SEGMENT_ROWS: usize = 1 << 15;
const EVERY: Duration = Duration::from_secs(2);
const ATTACH: Duration = Duration::from_secs(30);
const LOADING: Duration = Duration::from_secs(600);

/// Where a round of a sync stands. Merging comes after the round is answered: it only makes searches cheaper.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    Words,
    Meaning,
    Merging,
    Done,
}

#[derive(Clone)]
struct Job {
    phase: Phase,
    round: u64,
    again: bool,
    started: Moment,
    synced: Synced,
    stages: Vec<Stage>,
}

impl Job {
    fn fresh(name: &str, round: u64, started: Moment) -> Self {
        let synced = Synced { name: name.to_owned(), state: "syncing words".to_owned(), ..Synced::default() };
        Self { phase: Phase::Words, round, again: false, started, synced, stages: Vec::new() }
    }
}

pub(crate) struct Order {
    pub(crate) name: String,
    pub(crate) collection: Arc<Collection>,
    pub(crate) folder: PathBuf,
    pub(crate) pool: Arc<Pool>,
    pub(crate) models: Arc<Models>,
}

/// The sync jobs of an engine, one per collection. A sync asked for while one runs is one more round of it, so that
/// what changed before the call is always synced.
#[derive(Default)]
pub(crate) struct Jobs {
    held: Mutex<BTreeMap<String, Job>>,
    changed: Condvar,
}

impl Jobs {
    /// Starts a round of the collection's sync, or asks the running job for one more; returns the round to wait for.
    pub(crate) fn start(self: &Arc<Self>, order: Order) -> Result<u64, String> {
        let mut held = locked(&self.held);
        let round = held.get(&order.name).map_or(1, |job| job.round + 1);
        if let Some(job) = held.get_mut(&order.name).filter(|job| job.phase != Phase::Done) {
            job.again = true;
            return Ok(round);
        }
        held.insert(order.name.clone(), Job::fresh(&order.name, round, order.collection.clock().now()));
        drop(held);
        let jobs = Arc::clone(self);
        let name = order.name.clone();
        spawned(&format!("sift-sync-{name}"), move || jobs.rounds(&order)).map_err(|error| {
            self.ended(&name, |job| job.synced.fault = Some(format!("the sync could not start: {error}")));
            error.to_string()
        })?;
        Ok(round)
    }

    pub(crate) fn wait(
        &self,
        rounds: &[(String, u64)],
        wait: Wait,
        patience: Duration,
        now: &dyn Fn() -> Moment,
    ) -> Vec<Synced> {
        let wanted = match wait {
            Wait::Nothing => Phase::Words,
            Wait::Words => Phase::Meaning,
            Wait::Meaning => Phase::Merging,
        };
        let pending = |held: &mut BTreeMap<String, Job>| {
            let behind = |job: &Job, round: u64| job.round < round || (job.round == round && job.phase < wanted);
            rounds.iter().any(|(name, round)| held.get(name).is_some_and(|job| behind(job, *round)))
        };
        let held = awaited(&self.changed, locked(&self.held), patience, pending);
        let shown = rounds.iter().filter_map(|(name, _)| held.get(name));
        let millis = |job: &Job| u64::try_from(now().since(job.started).as_millis()).unwrap_or(u64::MAX);
        shown.map(|job| Synced { elapsed_ms: millis(job), ..job.synced.clone() }).collect()
    }

    pub(crate) fn phase(&self, name: &str) -> Option<String> {
        let held = locked(&self.held);
        held.get(name).and_then(|job| match job.phase {
            Phase::Words | Phase::Meaning => Some(job.synced.state.clone()),
            Phase::Merging => Some("merging segments".to_owned()),
            Phase::Done => None,
        })
    }

    pub(crate) fn stages(&self, name: &str) -> Vec<Stage> {
        locked(&self.held).get(name).map_or_else(Vec::new, |job| job.stages.clone())
    }

    fn rounds(&self, order: &Order) {
        loop {
            self.run(order);
            let mut held = locked(&self.held);
            let Some(job) = held.get_mut(&order.name) else { break };
            // Under the same lock as `start`: a round asked for now is either run here or starts a new job.
            let again = job.again;
            if again {
                *job = Job::fresh(&order.name, job.round + 1, order.collection.clock().now());
            } else {
                job.phase = Phase::Done;
            }
            drop(held);
            self.changed.notify_all();
            if !again {
                break;
            }
        }
    }

    fn run(&self, order: &Order) {
        let source = order.folder.to_string_lossy().into_owned();
        let plan = Plan { policy: Policy::STANDARD, segment_rows: SEGMENT_ROWS, every: EVERY, rooms: ROOMS, source };
        let words = sync(&order.pool, &order.collection, Arc::new(Folder::new(order.folder.clone())), plan);
        let report = match words {
            Ok(report) => report,
            Err(failure) => return self.answered(&order.name, |job| job.synced.fault = Some(failure.to_string())),
        };
        self.update(&order.name, |job| {
            worded(&mut job.synced, &report);
            job.stages.clone_from(&report.stages);
            job.phase = Phase::Meaning;
            "encoding".clone_into(&mut job.synced.state);
        });
        if order.models.set() {
            let meaning = order.models.encoder(LOADING).and_then(|encoder| {
                encoded(&order.pool, &order.collection, &encoder, ATTACH).map_err(|failure| failure.to_string())
            });
            self.update(&order.name, |job| match meaning {
                Ok(meaning) => {
                    job.synced.encoded = meaning.encoded;
                    job.synced.fault = meaning.failed.map(|reason| format!("meaning: {reason}"));
                    job.stages.extend(meaning.stages);
                }
                Err(reason) => job.synced.fault = Some(format!("meaning: {reason}")),
            });
        }
        self.answered(&order.name, |_| {});
        if let Err(failure) = merges(&order.collection) {
            self.update(&order.name, |job| {
                job.synced.fault.get_or_insert_with(|| format!("merging: {failure}"));
                "failed".clone_into(&mut job.synced.state);
            });
        }
    }

    fn update(&self, name: &str, change: impl FnOnce(&mut Job)) {
        if let Some(job) = locked(&self.held).get_mut(name) {
            change(job);
        }
        self.changed.notify_all();
    }

    /// Ends a round for those waiting on it: done or failed; its segments may still be merged.
    fn answered(&self, name: &str, change: impl FnOnce(&mut Job)) {
        self.update(name, |job| {
            change(job);
            job.phase = Phase::Merging;
            let state = if job.synced.fault.is_some() { "failed" } else { "done" };
            state.clone_into(&mut job.synced.state);
        });
    }

    fn ended(&self, name: &str, change: impl FnOnce(&mut Job)) {
        self.answered(name, change);
        self.update(name, |job| job.phase = Phase::Done);
    }
}

fn worded(synced: &mut Synced, report: &Report) {
    synced.added = report.added;
    synced.changed = report.changed;
    synced.removed = report.removed;
    synced.unchanged = report.unchanged;
    synced.skipped = report.skipped;
    synced.passages = report.passages;
    synced.failed.clone_from(&report.failed);
    synced.failures = report.failures;
}
