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
use sift_sched::chain::StageReport;
use sift_sched::pool::{Pool, unbroken};
use sift_store::failure::Failure;
use sift_sync::folder::Folder;
use sift_sync::merge::merges;
use sift_sync::{AgentLosses, Heard, Plan, ROOMS, Report, SEGMENT_BYTES, watched};

use crate::call::Wait;
use crate::fault::Fault;
use crate::handover::{Progress, RoundEnd, RoundEnds, completed, count, further};
use crate::lending::{Borrower, Lender, YIELDED, lent};
use crate::local::Local;
use crate::reply::{STOPPED_SYNC, SyncPhase, Synced};
use crate::starter::Starter;
const SEGMENT_ROWS: usize = 1 << 15;
const EVERY: Duration = Duration::from_secs(2);

struct SyncBorrower {
    jobs: Arc<Jobs>,
    name: String,
}

impl Borrower for SyncBorrower {
    fn overtaken(&self) -> Option<&'static str> {
        if self.jobs.stopped() {
            return Some(STOPPED_SYNC);
        }
        self.jobs.asked_again(&self.name).then_some(YIELDED)
    }
}

#[derive(Clone)]
struct SyncJob {
    round: u64,
    again: Option<Order>,
    started: Moment,
    synced: Synced,
    words: bool,
    passes_on: bool,
    endings: RoundEnds,
    stages: Vec<StageReport>,
    losses: Option<AgentLosses>,
}

impl SyncJob {
    fn first(name: &str, started: Moment) -> Self {
        let synced = Synced::queued(name);
        let (passes_on, endings, stages) = (false, RoundEnds::default(), Vec::new());
        Self { round: 1, again: None, started, synced, words: false, passes_on, endings, stages, losses: None }
    }

    fn next(&self, now: Moment) -> Self {
        let mut endings = self.endings.clone();
        if self.passes_on {
            endings.note(self.round, RoundEnd::PassedOn(self.running(now)));
        }
        Self { round: self.round.saturating_add(1), endings, ..Self::first(&self.synced.name, now) }
    }

    fn running(&self, now: Moment) -> Synced {
        Synced { elapsed_ms: millis(now.since(self.started)), ..self.synced.clone() }
    }

    fn settle(&mut self, now: Moment) {
        let synced = Synced { phase: SyncPhase::Done, ..self.running(now) };
        self.endings.note(self.round, RoundEnd::Settled(synced));
    }

    fn break_off(&mut self, reason: String, now: Moment) {
        (self.synced.fault, self.passes_on) = (Some(further(self.synced.fault.take(), reason)), false);
        self.settle(now);
    }

    fn note_failure(&mut self, step: &str, failure: &Failure) {
        let fault = format!("{step}: {failure}");
        self.endings.blame(self.round, fault.clone());
        self.synced.fault = Some(further(self.synced.fault.take(), fault));
    }

    fn runs(&self) -> bool {
        self.synced.phase != SyncPhase::Done
    }

    fn behind(&self, round: u64, wait: Wait) -> bool {
        (self.round < round && wait != Wait::Nothing)
            || (self.round == round
                && match wait {
                    Wait::Nothing => false,
                    Wait::Words => {
                        self.synced.phase != SyncPhase::Done && (!self.words || self.synced.phase < SyncPhase::Meaning)
                    }
                    Wait::Meaning => self.synced.phase < SyncPhase::Merging,
                    Wait::Pages => self.runs(),
                })
    }
}

#[derive(Clone)]
pub(crate) struct Order {
    pub(crate) name: String,
    pub(crate) local: Arc<Local>,
    pub(crate) folder: PathBuf,
    pub(crate) dimensions: Option<u32>,
    pub(crate) pool: Arc<Pool>,
    pub(crate) encoders: Option<Lender<dyn Encoder>>,
    pub(crate) converter: Arc<dyn Converter>,
}

pub(crate) struct Started {
    pub(crate) name: String,
    pub(crate) round: u64,
    begun: bool,
}

struct Follower<'a> {
    started: &'a Started,
    wait: Wait,
    round: u64,
    done: Option<Synced>,
    ended: Option<Synced>,
}

impl Follower<'_> {
    fn behind(&mut self, job: &SyncJob) -> bool {
        while let Some(ending) = job.endings.of(self.round) {
            match (ending, self.wait) {
                (RoundEnd::PassedOn(given), Wait::Meaning | Wait::Pages) => {
                    self.done = Some(completed(self.done.take(), given));
                    self.round = self.round.saturating_add(1);
                }
                (RoundEnd::PassedOn(own) | RoundEnd::Settled(own), _) => {
                    self.ended = Some(own);
                    break;
                }
            }
        }
        job.behind(self.round, self.wait)
    }

    fn told(self, job: &SyncJob, now: Moment) -> Synced {
        let queued = job.round < self.round;
        let standing = || if queued { Synced::queued(&self.started.name) } else { job.running(now) };
        completed(self.done, self.ended.unwrap_or_else(standing))
    }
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
        if self.stopped() {
            return Ok(Started { name, round: 0, begun: false });
        }
        if let Some(running) = held.get_mut(&name).filter(|job| job.runs()) {
            running.again = Some(order);
            return Ok(Started { name, round: running.round.saturating_add(1), begun: true });
        }
        let now = self.clock.now();
        let job = held.get(&name).map_or_else(|| SyncJob::first(&name, now), |former| former.next(now));
        let round = job.round;
        let jobs = Arc::clone(self);
        (self.starter)(format!("sift-sync-{name}"), Box::new(move || run_rounds(&jobs, order)))
            .map_err(|error| Fault::Failed(format!("no thread could be started for the sync: {error}")))?;
        held.insert(name.clone(), job);
        Ok(Started { name, round, begun: true })
    }

    pub(crate) fn synced(&self, started: &[Started], wait: Wait, patience: Duration) -> Vec<Synced> {
        let following = |one| Follower { started: one, wait, round: one.round, done: None, ended: None };
        let mut followed: Vec<Follower<'_>> = started.iter().map(following).collect();
        let pending = |held: &mut BTreeMap<String, SyncJob>| {
            let mut behind = false;
            for one in &mut followed {
                behind |= held.get(&one.started.name).is_some_and(|job| one.behind(job));
            }
            behind && !self.stopped()
        };
        let held = awaited(&self.changed, locked(&self.held), patience, pending);
        let now = self.clock.now();
        let told = |mut one: Follower<'_>| {
            if !one.started.begun {
                return Some(Synced::failed(&one.started.name, STOPPED_SYNC));
            }
            let job = held.get(&one.started.name)?;
            let cut = one.behind(job) && self.stopped();
            let synced = one.told(job, now);
            Some(if cut { synced.cut(STOPPED_SYNC) } else { synced })
        };
        followed.into_iter().filter_map(told).collect()
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    pub(crate) fn quiet(&self, patience: Duration) -> bool {
        let running = |held: &mut BTreeMap<String, SyncJob>| !self.stopped() && held.values().any(SyncJob::runs);
        !awaited(&self.changed, locked(&self.held), patience, running).values().any(SyncJob::runs)
    }

    pub(crate) fn phase(&self, name: &str) -> Option<SyncPhase> {
        locked(&self.held).get(name).map(|job| job.synced.phase).filter(|phase| *phase != SyncPhase::Done)
    }

    pub(crate) fn progress(&self, name: &str) -> Progress {
        let held = locked(&self.held);
        held.get(name).map_or_else(Progress::default, |job| Progress {
            stages: job.stages.clone(),
            last: job.endings.last().cloned(),
            losses: job.losses.clone().filter(|_| job.runs()),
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

pub(crate) fn unfinished(jobs: &Jobs) -> Vec<String> {
    let left = |job: &SyncJob| job.runs() || job.synced.stopped();
    locked(&jobs.held).iter().filter(|(_, job)| left(job)).map(|(name, _)| name.clone()).collect()
}

pub(crate) fn let_go(jobs: &Jobs, patience: Duration) {
    let runs = |held: &mut BTreeMap<String, SyncJob>| held.values().any(SyncJob::runs);
    let held = awaited(&jobs.changed, locked(&jobs.held), patience, runs);
    drop(held);
}

fn run_rounds(jobs: &Arc<Jobs>, first: Order) {
    let name = first.name.clone();
    let mut next = Some(first);
    while let Some(order) = next {
        SyncRound { jobs, order }.run();
        next = followed(jobs, &name);
    }
}

fn followed(jobs: &Jobs, name: &str) -> Option<Order> {
    let mut held = locked(&jobs.held);
    let job = held.get_mut(name)?;
    let mut next = job.again.take();
    if jobs.stopped() && next.take().is_some() {
        job.synced.fault = Some(STOPPED_SYNC.to_owned());
    }
    if next.is_some() {
        *job = job.next(jobs.clock.now());
    } else {
        job.synced.phase = SyncPhase::Done;
    }
    drop(held);
    jobs.changed.notify_all();
    next
}

struct SyncRound<'a> {
    jobs: &'a Arc<Jobs>,
    order: Order,
}

impl SyncRound<'_> {
    fn update(&self, change: impl FnOnce(&mut SyncJob)) {
        self.jobs.update(&self.order.name, change);
    }

    fn run(self) {
        if let Err(lost) = unbroken(|| self.sync()) {
            let now = self.jobs.clock.now();
            self.update(|job| job.break_off(lost.to_string(), now));
        }
    }

    fn sync(&self) {
        let order = &self.order;
        let borrowed = order.encoders.clone().map(|lender| {
            let borrower = SyncBorrower { jobs: Arc::clone(self.jobs), name: order.name.clone() };
            lent(lender, Box::new(borrower))
        });
        let (promised, unlent) = match borrowed {
            Some(Ok(lent)) => (Some(lent), None),
            Some(Err(why)) => (None, Some(format!("meaning: {why}"))),
            None => (None, None),
        };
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
        let folder = Folder::new(order.folder.clone());
        let ended = watched(&order.pool, &order.local.collection, Arc::new(folder), plan, &|heard| self.hear(heard));
        let failed = ended.is_err();
        self.update(|job| {
            match ended {
                Ok(report) => apply(job, &report),
                Err(failure) => job.synced.fault = Some(failure.to_string()),
            }
            if let Some(why) = unlent {
                job.synced.fault = Some(further(job.synced.fault.take(), why));
            }
        });
        self.answer();
        let rests = failed || self.jobs.stopped();
        let (step, merged) = if rests { ("clearing", Ok(0)) } else { ("merging", merges(&order.local.collection)) };
        let cleared = order.local.collection.files().clear();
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
            Heard::Losses(losses) => self.update(|job| job.losses.clone_from(&losses)),
        }
    }

    fn answer(&self) {
        let now = self.jobs.clock.now();
        self.update(|job| {
            if !job.passes_on {
                job.synced.phase = SyncPhase::Merging;
                job.settle(now);
            }
        });
    }
}

fn apply(job: &mut SyncJob, report: &Report) {
    count(&mut job.synced, report);
    job.losses = None;
    job.synced.encoded = report.encoded;
    job.synced.restarts = report.restarts;
    job.synced.retaken = report.retaken;
    job.synced.numberless = report.numberless;
    job.synced.numberless_files.clone_from(&report.numberless_files);
    job.stages.clone_from(&report.stages);
    if let Some(waiting) = &report.waiting {
        job.synced.note = Some(further(job.synced.note.take(), waiting.to_string()));
    }
    if let Some(why) = report.meaning.as_ref().map(ToString::to_string) {
        job.passes_on = why.ends_with(YIELDED);
        if !job.passes_on {
            job.synced.fault = Some(if why == STOPPED_SYNC { why } else { format!("meaning: {why}") });
        }
    }
}
