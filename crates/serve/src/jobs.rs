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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    Words,
    Meaning,
    Done,
}

#[derive(Clone)]
struct Job {
    phase: Phase,
    started: Moment,
    synced: Synced,
    stages: Vec<Stage>,
}

pub(crate) struct Order {
    pub(crate) name: String,
    pub(crate) collection: Arc<Collection>,
    pub(crate) folder: PathBuf,
    pub(crate) pool: Arc<Pool>,
    pub(crate) models: Arc<Models>,
}

#[derive(Default)]
pub(crate) struct Jobs {
    held: Mutex<BTreeMap<String, Job>>,
    changed: Condvar,
}

impl Jobs {
    pub(crate) fn start(self: &Arc<Self>, order: Order) -> Result<(), String> {
        let mut held = locked(&self.held);
        if held.get(&order.name).is_some_and(|job| job.phase != Phase::Done) {
            return Ok(());
        }
        let started = order.collection.clock().now();
        let synced = Synced { name: order.name.clone(), state: "syncing words".to_owned(), ..Synced::default() };
        held.insert(order.name.clone(), Job { phase: Phase::Words, started, synced, stages: Vec::new() });
        drop(held);
        let jobs = Arc::clone(self);
        let name = order.name.clone();
        spawned(&format!("sift-sync-{name}"), move || jobs.run(&order)).map(|_| ()).map_err(|error| {
            self.ended(&name, |job| job.synced.fault = Some(format!("the sync could not start: {error}")));
            error.to_string()
        })
    }

    pub(crate) fn wait(
        &self,
        names: &[String],
        wait: Wait,
        patience: Duration,
        now: &dyn Fn() -> Moment,
    ) -> Vec<Synced> {
        let wanted = match wait {
            Wait::Nothing => Phase::Words,
            Wait::Words => Phase::Meaning,
            Wait::Meaning => Phase::Done,
        };
        let pending = |held: &mut BTreeMap<String, Job>| {
            names.iter().any(|name| held.get(name).is_some_and(|job| job.phase < wanted))
        };
        let held = awaited(&self.changed, locked(&self.held), patience, pending);
        let shown = names.iter().filter_map(|name| held.get(name));
        let millis = |job: &Job| u64::try_from(now().since(job.started).as_millis()).unwrap_or(u64::MAX);
        shown.map(|job| Synced { elapsed_ms: millis(job), ..job.synced.clone() }).collect()
    }

    pub(crate) fn phase(&self, name: &str) -> Option<String> {
        let held = locked(&self.held);
        held.get(name).filter(|job| job.phase != Phase::Done).map(|job| job.synced.state.clone())
    }

    pub(crate) fn stages(&self, name: &str) -> Vec<Stage> {
        locked(&self.held).get(name).map_or_else(Vec::new, |job| job.stages.clone())
    }

    fn run(&self, order: &Order) {
        let source = order.folder.to_string_lossy().into_owned();
        let plan = Plan { policy: Policy::STANDARD, segment_rows: SEGMENT_ROWS, every: EVERY, rooms: ROOMS, source };
        let words = sync(&order.pool, &order.collection, Arc::new(Folder::new(order.folder.clone())), plan);
        let report = match words {
            Ok(report) => report,
            Err(failure) => return self.ended(&order.name, |job| job.synced.fault = Some(failure.to_string())),
        };
        self.update(&order.name, |job| {
            worded(&mut job.synced, &report);
            job.stages.clone_from(&report.stages);
            job.phase = Phase::Meaning;
            "encoding".clone_into(&mut job.synced.state);
        });
        if !order.models.set() {
            return self.merged(order);
        }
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
        self.merged(order);
    }

    fn merged(&self, order: &Order) {
        let fault = locked(&self.held).get(&order.name).and_then(|job| job.synced.fault.clone());
        self.update(&order.name, |job| "merging segments".clone_into(&mut job.synced.state));
        let merged = merges(&order.collection);
        self.ended(&order.name, |job| {
            job.synced.fault = fault.or_else(|| merged.err().map(|failure| format!("merging: {failure}")));
        });
    }

    fn update(&self, name: &str, change: impl FnOnce(&mut Job)) {
        if let Some(job) = locked(&self.held).get_mut(name) {
            change(job);
        }
        self.changed.notify_all();
    }

    fn ended(&self, name: &str, change: impl FnOnce(&mut Job)) {
        self.update(name, |job| {
            change(job);
            job.phase = Phase::Done;
            let state = if job.synced.fault.is_some() { "failed" } else { "done" };
            state.clone_into(&mut job.synced.state);
        });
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
