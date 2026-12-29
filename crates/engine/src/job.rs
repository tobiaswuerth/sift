use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sift_convert::Converter;
use sift_core::hash::ContentHash;
use sift_core::time::{Moment, millis};
use sift_encode::Encoder;
use sift_sched::chain::StageReport;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;
use sift_store::totals::PageSum;
use sift_sync::report::RecallCause;
use sift_sync::{AgentLosses, EnteredLate, Heard, LostWork, ReadingEnd, ReadingsSoFar, Report};

use crate::call::Wait;
use crate::handover::{RoundEnd, RoundEnds, RoundTold, completed, count, further};
use crate::lending::{ENCODING, Lender};
use crate::local::Local;
use crate::models::PagesHindered;
use crate::page_reply::PagesTold;
use crate::reading::{PagesCounted, ReadingFacts, ReadingOrder, ReadingStage};
use crate::reply::{STOPPED_SYNC, SyncPhase, Synced};
use crate::store_changes::StoreChanges;

#[derive(Clone)]
pub(crate) struct Order {
    pub(crate) name: String,
    pub(crate) local: Arc<Local>,
    pub(crate) folder: PathBuf,
    pub(crate) dimensions: Option<u32>,
    pub(crate) pool: Arc<Pool>,
    pub(crate) encoders: Option<Lender<dyn Encoder>>,
    pub(crate) readers: Option<ReadingOrder>,
    pub(crate) converter: Arc<dyn Converter>,
}

#[derive(Clone, Default)]
pub(crate) struct LossesHeld {
    pub(crate) passages: Option<AgentLosses>,
    pub(crate) page: Option<AgentLosses>,
}

impl LossesHeld {
    pub(crate) fn told(&self) -> impl Iterator<Item = String> {
        let passages = self.passages.as_ref().map(|losses| losses.over(LostWork::Passages));
        passages.into_iter().chain(self.page.as_ref().map(|losses| losses.over(LostWork::Page)))
    }
}

#[derive(Default)]
pub(crate) struct Progress {
    pub(crate) stages: Vec<StageReport>,
    pub(crate) last: Option<Synced>,
    pub(crate) losses: LossesHeld,
    pub(crate) pages: LivePages,
    pub(crate) settled: ReadingFacts,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RoundFate {
    Settles,
    PassesOn,
    ReadingCut,
}

#[derive(Default)]
pub(crate) enum LivePages {
    #[default]
    None,
    Heard(Box<PagesTold>),
    Unheard,
}

#[derive(Clone)]
struct RoundHeard {
    started: Moment,
    synced: Synced,
    pages: PagesCounted,
    reading: ReadingFacts,
    late: EnteredLate,
    words: bool,
    stages: Vec<StageReport>,
    losses: LossesHeld,
    unwritten: Option<StoreChanges>,
}

#[derive(Clone)]
pub(crate) struct SyncJob {
    pub(crate) round: u64,
    pub(crate) again: Option<Order>,
    heard: RoundHeard,
    fate: RoundFate,
    endings: RoundEnds,
}

impl SyncJob {
    pub(crate) fn first(name: &str, started: Moment) -> Self {
        Self {
            round: 1,
            again: None,
            heard: RoundHeard::of(name, started),
            fate: RoundFate::Settles,
            endings: RoundEnds::default(),
        }
    }

    pub(crate) fn next(&self, now: Moment) -> Self {
        let mut endings = self.endings.clone();
        if self.fate == RoundFate::PassesOn {
            endings.note(self.round, RoundEnd::PassedOn(self.heard.told(now)));
        }
        let mut next = Self::first(&self.heard.synced.name, now);
        let recalled = self.heard.reading_called_back();
        next.heard.pages.taken_up = recalled && self.fate == RoundFate::PassesOn;
        Self { round: self.round.saturating_add(1), endings, ..next }
    }

    fn settle(&mut self, now: Moment) {
        if self.heard.reading.stage == ReadingStage::Underway {
            self.heard.reading.stage = ReadingStage::Over;
        }
        self.heard.unwritten = None;
        let told = self.heard.told(now);
        let synced = Synced { phase: SyncPhase::Done, ..told.synced };
        self.endings.note(self.round, RoundEnd::Settled(RoundTold { synced, ..told }));
    }

    pub(crate) fn cut(&self) -> Self {
        let mut cut = self.clone();
        cut.heard.synced.fault = Some(STOPPED_SYNC.to_owned());
        if cut.heard.reading.stage == ReadingStage::Underway {
            cut.heard.reading.ended.get_or_insert(ReadingEnd::Recalled(RecallCause::Stopped));
        }
        cut
    }

    pub(crate) fn break_off(&mut self, reason: String, now: Moment) {
        (self.heard.synced.fault, self.fate) =
            (Some(further(self.heard.synced.fault.take(), reason)), RoundFate::Settles);
        self.settle(now);
    }

    pub(crate) fn note_failure(&mut self, step: &str, failure: &Failure) {
        let fault = format!("{step}: {failure}");
        self.endings.blame(self.round, fault.clone());
        self.heard.synced.fault = Some(further(self.heard.synced.fault.take(), fault));
    }

    pub(crate) fn runs(&self) -> bool {
        self.heard.synced.phase != SyncPhase::Done
    }

    pub(crate) fn behind(&self, round: u64, wait: Wait) -> bool {
        (self.round < round && wait != Wait::Nothing)
            || (self.round == round
                && match wait {
                    Wait::Nothing => false,
                    Wait::Words => {
                        self.heard.synced.phase != SyncPhase::Done
                            && (!self.heard.words || self.heard.synced.phase < SyncPhase::Meaning)
                    }
                    Wait::Meaning => self.heard.synced.phase < SyncPhase::Pages,
                    Wait::Pages => self.heard.synced.phase < SyncPhase::Merging,
                })
    }
}

impl RoundHeard {
    fn of(name: &str, started: Moment) -> Self {
        Self {
            started,
            synced: Synced::queued(name),
            pages: PagesCounted::default(),
            reading: ReadingFacts::default(),
            late: EnteredLate::default(),
            words: false,
            stages: Vec::new(),
            losses: LossesHeld::default(),
            unwritten: None,
        }
    }

    fn told(&self, now: Moment) -> RoundTold {
        self.told_with(now, None)
    }

    fn told_with(&self, now: Moment, hindrance: Option<PagesHindered>) -> RoundTold {
        let pages = self.pages.clone().with(&ReadingFacts { hindrance, ..self.reading.clone() });
        let synced = Synced { elapsed_ms: millis(now.since(self.started)), pages, ..self.synced.clone() };
        RoundTold { synced, late: self.late, counted: self.words }
    }

    const fn reading_called_back(&self) -> bool {
        self.pages.told.held.documents > 0 && matches!(self.reading.ended, Some(ReadingEnd::Recalled(_)))
    }

    fn count(&mut self, report: &Report, round: &RoundPlan) {
        count(&mut self.synced, report);
        self.late = report.entered_late;
        (self.pages.told, self.pages.owed) = (report.reading.clone(), round.owed());
        self.stages.clone_from(&report.stages);
        let (ended, unfit) = (report.reading.ended.clone(), round.unfit.clone());
        let finished = self.reading.finished;
        self.reading = ReadingFacts { stage: round.stage, finished, ended, unfit, by: round.by, hindrance: None };
    }

    fn hear(&mut self, report: &Report, round: &RoundPlan) {
        self.count(report, round);
        self.words = true;
        if round.encodes {
            self.synced.phase = SyncPhase::Meaning;
        }
    }

    fn apply(&mut self, report: &Report, round: &RoundPlan, stage: ReadingStage) -> RoundFate {
        self.count(report, round);
        self.losses.passages = None;
        self.reading.stage = stage;
        let called_back = self.reading_called_back();
        let synced = &mut self.synced;
        synced.encoded = report.encoded;
        synced.restarts = report.restarts;
        synced.retaken = report.retaken;
        synced.numberless = report.numberless;
        synced.numberless_files.clone_from(&report.numberless_files);
        synced.note = report.waiting.as_ref().map(ToString::to_string);
        let given_way = |meaning: &String| meaning == ENCODING.yielded;
        let recalled = called_back || report.meaning.as_ref().is_some_and(given_way);
        let passes_on = recalled && round.yielded.load(Ordering::SeqCst);
        let unmeant = report.meaning.as_ref().filter(|meaning| !given_way(meaning)).or(round.unlent.as_ref());
        synced.fault = unmeant.map(|why| if why == STOPPED_SYNC { why.clone() } else { format!("meaning: {why}") });
        if passes_on {
            RoundFate::PassesOn
        } else if called_back && self.reading.ended == Some(ReadingEnd::Recalled(RecallCause::Stopped)) {
            RoundFate::ReadingCut
        } else {
            RoundFate::Settles
        }
    }
}

pub(crate) fn hear(job: &mut SyncJob, heard: Heard, round: &RoundPlan) {
    let own = &mut job.heard;
    match heard {
        Heard::Words(report) => own.hear(&report, round),
        Heard::AllButPages(report) => {
            job.fate = own.apply(&report, round, round.stage);
            if job.fate != RoundFate::PassesOn {
                own.synced.phase = SyncPhase::Pages;
            }
        }
        Heard::Pages(at_work) => {
            own.pages.told.held = at_work.held;
            (own.reading.stage, own.reading.finished) = (ReadingStage::Underway, at_work.finished);
        }
        Heard::Stages(stages) => own.stages = stages,
        Heard::Losses(losses) => own.losses.passages = losses,
        Heard::PageLosses(losses) => own.losses.page = losses,
        Heard::LinkLost => own.synced.restarts = own.synced.restarts.saturating_add(1),
        Heard::Readings(ReadingsSoFar::Unwritten) => own.unwritten = Some(round.local.changes.clone()),
        Heard::Readings(ReadingsSoFar::InTheStore) => own.unwritten = None,
    }
}

pub(crate) fn end(job: &mut SyncJob, ended: Result<Report, Failure>, round: &RoundPlan) {
    match ended {
        Ok(report) => job.fate = job.heard.apply(&report, round, round.over()),
        Err(failure) => job.heard.synced.fault = Some(failure.to_string()),
    }
}

pub(crate) fn answer(job: &mut SyncJob, now: Moment) {
    if job.fate != RoundFate::PassesOn {
        job.heard.synced.phase = SyncPhase::Merging;
        job.settle(now);
    }
}

pub(crate) fn refuse_next(job: &mut SyncJob) {
    if job.again.take().is_some() {
        job.heard.synced.fault = Some(STOPPED_SYNC.to_owned());
    }
}

pub(crate) fn go_on(job: &mut SyncJob, now: Moment) -> Option<Order> {
    let next = job.again.take();
    if next.is_some() {
        *job = job.next(now);
    } else {
        job.heard.synced.phase = SyncPhase::Done;
    }
    next
}

pub(crate) fn phase(job: &SyncJob) -> Option<SyncPhase> {
    Some(job.heard.synced.phase).filter(|phase| *phase != SyncPhase::Done)
}

pub(crate) fn unwritten(job: &SyncJob) -> Option<u64> {
    job.heard.unwritten.as_ref().filter(|_| job.runs()).map(StoreChanges::made)
}

pub(crate) fn losses(job: &SyncJob) -> LossesHeld {
    if job.runs() { job.heard.losses.clone() } else { LossesHeld::default() }
}

pub(crate) fn progress(job: &SyncJob, now: Moment, hindrance: Option<PagesHindered>) -> Progress {
    let (stages, last) = (job.heard.stages.clone(), job.endings.last().cloned());
    if !job.runs() {
        return Progress { stages, last, settled: job.heard.reading.clone(), ..Progress::default() };
    }
    let pages = if job.heard.words || job.heard.reading.stage == ReadingStage::Underway {
        LivePages::Heard(Box::new(job.heard.told_with(now, hindrance).synced.pages))
    } else {
        LivePages::Unheard
    };
    Progress { stages, last, losses: losses(job), pages, settled: ReadingFacts::default() }
}

pub(crate) fn cuts_a_sync(job: &SyncJob) -> bool {
    let reads_alone = job.heard.synced.phase == SyncPhase::Pages || job.fate == RoundFate::ReadingCut;
    job.heard.synced.stopped() || job.runs() && (!reads_alone || job.again.is_some())
}

pub(crate) fn cuts_pages(job: &SyncJob) -> bool {
    let reads = job.runs() && job.heard.pages.told.held.pages_left > 0;
    reads || job.heard.synced.phase == SyncPhase::Pages || job.fate == RoundFate::ReadingCut
}

pub(crate) struct RoundPlan {
    pub(crate) encodes: bool,
    pub(crate) unlent: Option<String>,
    pub(crate) unfit: Option<String>,
    pub(crate) by: Option<ContentHash>,
    pub(crate) yielded: Arc<AtomicBool>,
    pub(crate) stage: ReadingStage,
    pub(crate) local: Arc<Local>,
}

impl RoundPlan {
    pub(crate) const fn over(&self) -> ReadingStage {
        match self.stage {
            ReadingStage::Unset => ReadingStage::Unset,
            ReadingStage::Underway | ReadingStage::Over => ReadingStage::Over,
        }
    }

    fn owed(&self) -> PageSum {
        self.local.collection.snapshot().manifest().totals.owed
    }
}

pub(crate) struct Started {
    pub(crate) name: String,
    pub(crate) round: u64,
    pub(crate) begun: bool,
}

pub(crate) struct Follower<'a> {
    pub(crate) started: &'a Started,
    wait: Wait,
    round: u64,
    done: Option<Synced>,
    ended: Option<RoundTold>,
}

impl<'a> Follower<'a> {
    pub(crate) const fn of(started: &'a Started, wait: Wait) -> Self {
        Self { started, wait, round: started.round, done: None, ended: None }
    }

    pub(crate) fn behind(&mut self, job: &SyncJob) -> bool {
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

    pub(crate) fn told(self, job: &SyncJob, now: Moment, hindrance: Option<PagesHindered>) -> Synced {
        let name = &self.started.name;
        let queued = || RoundTold { synced: Synced::queued(name), ..RoundTold::default() };
        let standing = || if job.round < self.round { queued() } else { job.heard.told_with(now, hindrance) };
        completed(self.done, self.ended.unwrap_or_else(standing))
    }
}
