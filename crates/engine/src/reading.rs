use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_proto::reading::SCAN_LONGEST;
use sift_store::totals::PageSum;
use sift_sync::lent::never;
use sift_sync::{Drawers, HeldBack, PageReaders, ReaderGiven, ReadingEnd, ReadingModels, ReadingTold};

use crate::lending::{Lender, LentOut, READING, Unlent, WantedBack, lent_out};
use crate::models::{PagesHindered, PagesRead};
use crate::page_reply::{PagesReading, PagesTold};

#[derive(Clone)]
pub(crate) struct ReadingOrder {
    pub(crate) lender: Lender<PagesRead>,
    pub(crate) drawers: Drawers,
}

pub(crate) fn page_readers(order: &ReadingOrder, wanted_back: WantedBack) -> Option<PageReaders> {
    let readers =
        |reading, recall| PageReaders { reading, longest: SCAN_LONGEST, recall, drawers: order.drawers.clone() };
    match lent_out(Lender::clone(&order.lender), wanted_back) {
        Err(Unlent::Unset) => None,
        Err(Unlent::Unfit(why)) => Some(readers(ReaderGiven::Unfit { why }, never())),
        Ok(LentOut { model, recall }) => {
            let PagesRead { models, identity } = &*model;
            let reading = ReaderGiven::Ready(ReadingModels { models: Arc::clone(models), identity: *identity });
            Some(readers(reading, recall))
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ReadingStage {
    #[default]
    Unset,
    Underway,
    Over,
}

#[derive(Clone, Default)]
pub(crate) struct ReadingFacts {
    pub(crate) stage: ReadingStage,
    pub(crate) finished: u64,
    pub(crate) ended: Option<ReadingEnd>,
    pub(crate) unfit: Option<String>,
    pub(crate) by: Option<ContentHash>,
    pub(crate) hindrance: Option<PagesHindered>,
}

impl ReadingFacts {
    pub(crate) fn state(&self, held: HeldBack, owed: PageSum) -> PagesReading {
        match (&self.ended, self.stage) {
            (Some(ReadingEnd::Recalled(_)), _) if held.documents == 0 => PagesReading::Idle,
            (Some(ReadingEnd::Recalled(cause)), _) => PagesReading::Recalled(READING.said(cause)),
            (Some(ReadingEnd::Failed(why)), _) => PagesReading::Ended(why.clone()),
            (None, ReadingStage::Unset) if held.documents > 0 || owed.pages > 0 => PagesReading::Unset,
            (None, ReadingStage::Underway) if held.documents > 0 => self.under_way(held),
            (None, _) => {
                let unfit = self.unfit.clone().filter(|_| owed.pages > 0);
                unfit.map_or(PagesReading::Idle, PagesReading::Ended)
            }
        }
    }

    fn under_way(&self, held: HeldBack) -> PagesReading {
        let finished = self.finished;
        match self.hindrance.clone().filter(|_| held.pages_left > 0) {
            Some(PagesHindered::AgentAway(why) | PagesHindered::NoRoom(why)) => PagesReading::Waiting(why),
            Some(PagesHindered::Unable(why)) => PagesReading::Ended(why),
            Some(PagesHindered::PicturesAlone(why)) => PagesReading::Underway { finished, pictures_wait: Some(why) },
            None => PagesReading::Underway { finished, pictures_wait: None },
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct PagesCounted {
    pub(crate) told: ReadingTold,
    pub(crate) owed: PageSum,
    pub(crate) taken_up: bool,
}

impl PagesCounted {
    pub(crate) fn with(self, reading: &ReadingFacts) -> PagesTold {
        let Self { told, owed, taken_up } = self;
        let ReadingTold { entered, held, at_most, without_room, left, lost_readings, .. } = told;
        let reading = reading.state(held, owed);
        PagesTold { held, at_most, owed, reading, entered, without_room, left, lost_readings, taken_up }
    }
}
