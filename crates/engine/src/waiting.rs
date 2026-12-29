use std::time::Duration;

use sift_core::time::Clock;
use sift_search::answer::Scope;
use sift_sync::{LostWork, PagesHeard};

use crate::call::{Syncing, Wait};
use crate::handover::further;
use crate::jobs::{Jobs, Started};
use crate::models::ModelsHeld;
use crate::pages::{ReaderChosen, pages_waiting};
use crate::reading::{Readings, restarted};
use crate::reply::{PagesReading, PagesWaiting, SyncPhase, Synced};
use crate::turns::PagesTurn;

pub(crate) struct SyncWait<'a> {
    pub(crate) jobs: &'a Jobs,
    pub(crate) readings: &'a Readings,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) reader: ReaderChosen,
    pub(crate) models: &'a ModelsHeld,
}

impl SyncWait<'_> {
    pub(crate) fn synced(&self, scopes: &[Scope], started: &[Started], syncing: &Syncing) -> Vec<Synced> {
        let begun = self.clock.now();
        let mut synced = self.jobs.synced(started, syncing.wait, syncing.patience);
        for one in &mut synced {
            let left = syncing.patience.saturating_sub(self.clock.now().since(begun));
            let patience = if syncing.wait == Wait::Pages { left } else { Duration::ZERO };
            let Some(scope) = scopes.iter().find(|scope| scope.name == one.name) else { continue };
            let turn = self.readings.turn(&scope.name, patience);
            one.pages = self.counted(scope, turn);
            one.restarts = self.restarts(one);
            if let PagesReading::Ended(why) = &one.pages.reading
                && syncing.wait == Wait::Pages
            {
                one.fault = one.fault.take().or_else(|| Some(format!("pages: {why}")));
            }
            if one.fault.is_none() {
                one.note = self
                    .awaited(one)
                    .into_iter()
                    .chain(self.losses(&one.name))
                    .fold(one.note.take(), |note, why| Some(further(note, why)));
            }
        }
        synced
    }

    fn restarts(&self, one: &Synced) -> u64 {
        let pages = if self.reader == ReaderChosen::One { restarted(self.readings, &one.name) } else { 0 };
        one.restarts.saturating_add(pages)
    }

    pub(crate) fn last(&self, name: &str) -> Option<Synced> {
        let last = self.jobs.progress(name).last?;
        let restarts = if self.jobs.phase(name).is_none() { self.restarts(&last) } else { last.restarts };
        Some(Synced { restarts, ..last })
    }

    fn awaited(&self, one: &Synced) -> Option<String> {
        let [encoder, _, reader] = self.models.awaited();
        let paged = matches!(one.pages.reading, PagesReading::Next | PagesReading::Underway { .. });
        if one.phase == SyncPhase::Meaning { encoder } else { reader.filter(|_| paged) }
    }

    pub(crate) fn losses(&self, name: &str) -> Option<String> {
        let passages = self.jobs.progress(name).losses.map(|lost| lost.over(LostWork::Passages));
        let turn = self.readings.turn(name, Duration::ZERO);
        let pages = if let Some(PagesTurn::Underway(PagesHeard { losses, .. })) = turn { losses } else { None };
        passages
            .into_iter()
            .chain(pages.map(|lost| lost.over(LostWork::Page)))
            .fold(None, |note, why| Some(further(note, why)))
    }

    pub(crate) fn pages(&self, scope: &Scope, patience: Duration) -> PagesWaiting {
        self.counted(scope, self.readings.turn(&scope.name, patience))
    }

    fn counted(&self, scope: &Scope, turn: Option<PagesTurn>) -> PagesWaiting {
        pages_waiting(&scope.collection.snapshot().manifest().totals, turn, self.reader)
    }
}
