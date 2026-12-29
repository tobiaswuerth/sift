use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sift_core::hash::ContentHash;
use sift_core::time::{Moment, millis};
use sift_sched::chain::StageReport;
use sift_store::totals::PageSum;
use sift_sync::report::RecallCause;
use sift_sync::{AgentLosses, EnteredLate, LostWork, ReadingEnd, Report};

use crate::handover::{RoundTold, take_counts};
use crate::local::Local;
use crate::models::PagesHindered;
use crate::reading::{PagesCounted, ReadingFacts, ReadingStage};
use crate::reply::{SyncPhase, Synced};
use crate::store_changes::StoreChanges;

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoundFate {
    Settles,
    PassesOn,
    ReadingCut,
}

#[derive(Clone)]
pub(crate) struct RoundHeard {
    pub(crate) started: Moment,
    pub(crate) synced: Synced,
    pub(crate) pages: PagesCounted,
    pub(crate) reading: ReadingFacts,
    pub(crate) late: EnteredLate,
    pub(crate) words: bool,
    pub(crate) stages: Vec<StageReport>,
    pub(crate) losses: LossesHeld,
    pub(crate) unwritten: Option<StoreChanges>,
    pub(crate) cut_off: bool,
}

impl RoundHeard {
    pub(crate) fn of(name: &str, started: Moment) -> Self {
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
            cut_off: false,
        }
    }

    pub(crate) fn told(&self, now: Moment) -> RoundTold {
        self.told_with(now, None)
    }

    pub(crate) fn told_with(&self, now: Moment, hindrance: Option<PagesHindered>) -> RoundTold {
        let pages = self.pages.clone().with(&ReadingFacts { hindrance, ..self.reading.clone() });
        let synced = Synced { elapsed_ms: millis(now.since(self.started)), pages, ..self.synced.clone() };
        RoundTold { synced, late: self.late, counted: self.words }
    }

    pub(crate) const fn reading_called_back(&self) -> bool {
        self.pages.told.held.documents > 0 && matches!(self.reading.ended, Some(ReadingEnd::Recalled(_)))
    }

    fn count(&mut self, report: &Report, round: &RoundPlan) {
        take_counts(&mut self.synced, report);
        self.late = report.entered_late;
        (self.pages.told, self.pages.owed) = (report.reading.clone(), round.owed());
        self.stages.clone_from(&report.stages);
        let (ended, unfit) = (report.reading.ended.clone(), round.unfit.clone());
        let finished = self.reading.finished;
        self.reading = ReadingFacts { stage: round.stage, finished, ended, unfit, by: round.by, hindrance: None };
    }

    pub(crate) fn hear(&mut self, report: &Report, round: &RoundPlan) {
        self.count(report, round);
        self.words = true;
        if round.encodes {
            self.synced.phase = SyncPhase::Meaning;
        }
    }

    pub(crate) fn apply(&mut self, report: &Report, round: &RoundPlan, stage: ReadingStage) -> RoundFate {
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
        let given_way = report.recalled == Some(RecallCause::Yielded);
        let stopped = report.recalled == Some(RecallCause::Stopped);
        let passes_on = (called_back || given_way) && round.yielded.load(Ordering::SeqCst);
        let unmeant = report.meaning.as_ref().filter(|_| !given_way).or(round.unlent.as_ref());
        synced.fault = unmeant.map(|why| if stopped { why.clone() } else { format!("meaning: {why}") });
        self.cut_off = stopped;
        if passes_on {
            RoundFate::PassesOn
        } else if called_back && self.reading.ended == Some(ReadingEnd::Recalled(RecallCause::Stopped)) {
            RoundFate::ReadingCut
        } else {
            RoundFate::Settles
        }
    }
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

    pub(crate) fn owed(&self) -> PageSum {
        self.local.collection.snapshot().manifest().totals.owed
    }
}
