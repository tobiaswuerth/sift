use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::passages::Policy;
use sift_core::time::{Clock, Deadline};
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::pool::unbroken;
use sift_sync::folder::Folder;
use sift_sync::lent::Lent;
use sift_sync::merge::merges;
use sift_sync::report::RecallCause;
use sift_sync::{Plan, ROOMS, ReaderGiven, ReadingModels, SEGMENT_BYTES, watched};

use crate::fault::Fault;
use crate::job::{
    Follower, Order, Progress, Started, SyncJob, answer, cuts_a_sync, cuts_pages, end, go_on, hear, losses, phase,
    progress, refuse_next, unwritten,
};
use crate::lending::{ENCODING, Unlent, WantedBack, encoder_lent};
use crate::models::PagesHindered;
use crate::reading::{ReadingStage, page_readers};
use crate::reply::{LeftUndone, STOPPED_SYNC, SyncPhase, Synced};
use crate::round_heard::{LossesHeld, RoundPlan};
use crate::starter::Starter;

const SEGMENT_ROWS: usize = 1 << 15;
const THREADS_END: Duration = Duration::from_millis(500);
const FOLLOW_LOOK: Duration = Duration::from_millis(50);

pub(crate) type Hindered<'a> = &'a dyn Fn() -> Option<PagesHindered>;

pub(crate) struct Jobs {
    held: Mutex<BTreeMap<String, SyncJob>>,
    changed: Condvar,
    stopped: AtomicBool,
    clock: Arc<dyn Clock>,
    starter: Starter,
    look: Duration,
}

impl Jobs {
    pub(crate) fn new(clock: Arc<dyn Clock>, starter: Starter, look: Duration) -> Self {
        Self { held: Mutex::default(), changed: Condvar::new(), stopped: AtomicBool::new(false), clock, starter, look }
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

    pub(crate) fn synced(&self, started: &[Started], until: Option<Deadline>, hindered: Hindered<'_>) -> Vec<Synced> {
        let mut followed: Vec<Follower<'_>> = started.iter().map(Follower::of).collect();
        follow(self, &mut followed, until);
        let hindrance = hindered();
        let (held, now) = (locked(&self.held), self.clock.now());
        let told = |mut one: Follower<'_>| {
            if !one.started.begun {
                return Some(Synced::failed(&one.started.name, STOPPED_SYNC));
            }
            let job = held.get(&one.started.name)?;
            let cut = (one.behind(job) && self.stopped()).then(|| job.cut());
            let synced = one.told(cut.as_ref().unwrap_or(job), now, hindrance.clone());
            Some(Synced { fault: cut.map(|_| STOPPED_SYNC.to_owned()).or(synced.fault), ..synced })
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
        locked(&self.held).get(name).and_then(phase)
    }

    pub(crate) fn progress(&self, name: &str, hindrance: Option<PagesHindered>) -> Progress {
        let (held, now) = (locked(&self.held), self.clock.now());
        held.get(name).map_or_else(Progress::default, |job| progress(job, now, hindrance))
    }

    fn asked_again(&self, name: &str) -> bool {
        locked(&self.held).get(name).is_some_and(|job| job.again.is_some())
    }

    fn update(&self, name: &str, change: impl FnOnce(&mut SyncJob)) {
        locked(&self.held).get_mut(name).map_or_default(change);
        self.changed.notify_all();
    }
}

fn follow(jobs: &Jobs, followed: &mut [Follower<'_>], until: Option<Deadline>) {
    let mut pending = |held: &mut BTreeMap<String, SyncJob>| {
        let mut behind = false;
        for one in followed.iter_mut() {
            behind |= held.get(&one.started.name).is_some_and(|job| one.behind(job));
        }
        behind && !jobs.stopped()
    };
    let mut held = locked(&jobs.held);
    let late = || until.is_some_and(|until| until.passed(jobs.clock.as_ref()));
    while pending(&mut held) && !late() {
        held = awaited(&jobs.changed, held, FOLLOW_LOOK, &mut pending);
    }
    drop(held);
}

pub(crate) fn losses_now(jobs: &Jobs, name: &str) -> LossesHeld {
    locked(&jobs.held).get(name).map_or_else(LossesHeld::default, losses)
}

pub(crate) fn wait_out(jobs: &Jobs, patience: Duration) {
    let runs = |held: &mut BTreeMap<String, SyncJob>| held.values().any(SyncJob::runs);
    let mut held = awaited(&jobs.changed, locked(&jobs.held), THREADS_END, runs);
    let mut before = None;
    while let Some(changes) = changes_beside_unwritten(&held).filter(|changes| before != Some(*changes)) {
        before = Some(changes);
        held = awaited(&jobs.changed, held, patience, |held| changes_beside_unwritten(held).is_some());
    }
    drop(held);
}

fn changes_beside_unwritten(held: &BTreeMap<String, SyncJob>) -> Option<u64> {
    held.values().filter_map(unwritten).reduce(u64::saturating_add)
}

pub(crate) fn cut_off(jobs: &Jobs) -> LeftUndone {
    let held = locked(&jobs.held);
    let cut = held.iter().filter(|(_, job)| cuts_a_sync(job));
    let collections: Vec<String> = cut.map(|(name, _)| name.clone()).collect();
    match (collections.is_empty(), held.values().any(cuts_pages)) {
        (true, false) => LeftUndone::Nothing,
        (true, true) => LeftUndone::Pages,
        (false, false) => LeftUndone::Sync { collections },
        (false, true) => LeftUndone::SyncAndPages { collections },
    }
}

fn run_rounds(jobs: &Arc<Jobs>, first: Order) {
    let name = first.name.clone();
    let mut next = Some(first);
    while let Some(order) = next {
        SyncRound { jobs, order }.run();
        next = followed(jobs, &name);
    }
}

fn unfit(reader: &ReaderGiven) -> Option<String> {
    if let ReaderGiven::Unfit { why } = reader { Some(why.clone()) } else { None }
}

const fn identity(reader: &ReaderGiven) -> Option<ContentHash> {
    if let ReaderGiven::Ready(ReadingModels { identity, .. }) = reader { Some(*identity) } else { None }
}

fn followed(jobs: &Jobs, name: &str) -> Option<Order> {
    let mut held = locked(&jobs.held);
    let job = held.get_mut(name)?;
    if jobs.stopped() {
        refuse_next(job);
    }
    let next = go_on(job, jobs.clock.now());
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

    fn wanted_back(&self, yielded: &Arc<AtomicBool>) -> WantedBack {
        let (jobs, name) = (Arc::clone(self.jobs), self.order.name.clone());
        let yielded = Arc::clone(yielded);
        Box::new(move || {
            let again = jobs.asked_again(&name);
            yielded.fetch_or(again, Ordering::SeqCst);
            if again { Some(RecallCause::Yielded) } else { jobs.stopped().then_some(RecallCause::Stopped) }
        })
    }

    fn plan(&self, encoder: Option<Lent<dyn Encoder>>, yielded: &Arc<AtomicBool>) -> Plan {
        let wanted_back = self.wanted_back(yielded);
        let order = &self.order;
        Plan {
            policy: Policy::STANDARD,
            segment_rows: SEGMENT_ROWS,
            segment_bytes: SEGMENT_BYTES,
            every: self.jobs.look,
            rooms: ROOMS,
            source: order.folder.to_string_lossy().into_owned(),
            converter: Some(Arc::clone(&order.converter)),
            encoder,
            dimensions: order.dimensions,
            readers: order.readers.as_ref().and_then(|readers| page_readers(readers, wanted_back)),
        }
    }

    fn encoder(&self, yielded: &Arc<AtomicBool>) -> Option<Result<Lent<dyn Encoder>, Unlent>> {
        let lender = self.order.encoders.clone()?;
        Some(encoder_lent(lender, self.wanted_back(yielded)))
    }

    fn sync(&self) {
        let (order, yielded) = (&self.order, Arc::default());
        let (promised, unlent) = match self.encoder(&yielded) {
            Some(Ok(lent)) => (Some(lent), None),
            Some(Err(unlent)) => (None, Some(ENCODING.said(&unlent.cause()))),
            None => (None, None),
        };
        let plan = self.plan(promised, &yielded);
        let unfit = plan.readers.as_ref().and_then(|readers| unfit(&readers.reading));
        let by = plan.readers.as_ref().and_then(|readers| identity(&readers.reading));
        let stage = if plan.readers.is_some() { ReadingStage::Underway } else { ReadingStage::Unset };
        let local = Arc::clone(&order.local);
        let round = RoundPlan { encodes: order.encoders.is_some(), unlent, unfit, by, yielded, stage, local };
        let (folder, collection) = (Folder::new(order.folder.clone()), &order.local.collection);
        let ended = watched(&order.pool, collection, Arc::new(folder), plan, &|heard| {
            self.update(|job| hear(job, heard, &round));
        });
        let failed = ended.is_err();
        self.update(|job| end(job, ended, &round));
        let now = self.jobs.clock.now();
        self.update(|job| answer(job, now));
        let rests = failed || self.jobs.stopped();
        self.tidy((!rests).then_some(collection));
    }

    fn tidy(&self, merged: Option<&Arc<Collection>>) {
        let (step, merged) = merged.map_or(("clearing", Ok(0)), |collection| ("merging", merges(collection)));
        let cleared = self.order.local.collection.files().clear();
        if let Err(failure) = merged.and(cleared) {
            self.update(|job| job.note_failure(step, &failure));
        }
    }
}
