use std::time::Duration;

use sift_core::time::Clock;
use sift_search::answer::Scope;

use crate::call::{Syncing, Wait};
use crate::handover::further;
use crate::jobs::{Jobs, Started};
use crate::pages::{ReaderChosen, pages_waiting};
use crate::reading::Readings;
use crate::reply::{PagesReading, PagesWaiting, Synced};
use crate::turns::PagesTurn;

pub(crate) struct SyncWait<'a> {
    pub(crate) jobs: &'a Jobs,
    pub(crate) readings: &'a Readings,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) reader: ReaderChosen,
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
            if let Some(PagesTurn::Stepped { note, .. }) = &turn
                && self.reader == ReaderChosen::One
            {
                one.note = Some(further(one.note.take(), format!("the reader is {note}")));
            }
            one.pages = self.counted(scope, turn);
            if let PagesReading::Ended(why) = &one.pages.reading
                && syncing.wait == Wait::Pages
            {
                one.fault = one.fault.take().or_else(|| Some(format!("pages: {why}")));
            }
        }
        synced
    }

    pub(crate) fn pages(&self, scope: &Scope, patience: Duration) -> PagesWaiting {
        self.counted(scope, self.readings.turn(&scope.name, patience))
    }

    fn counted(&self, scope: &Scope, turn: Option<PagesTurn>) -> PagesWaiting {
        pages_waiting(&scope.collection.snapshot().manifest().totals, turn, self.reader)
    }
}
