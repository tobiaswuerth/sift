use std::time::Duration;

use sift_core::time::Moment;
use sift_encode::WorkerFault;

use super::links_lost::LinksLost;
use crate::hold_queue::PagesToGo;
use crate::losses::LossesTold;
use crate::page_reading::PageReading;
use crate::report::{Heard, HeldBack, PagesAtWork};
use crate::run::Run;

const HEARD_EVERY: Duration = Duration::from_secs(1);

pub(super) struct ReaderTelling<'a> {
    run: &'a Run,
    reading: &'a PageReading,
    hear: &'a (dyn Fn(Heard) + Sync),
    heard: Moment,
    links: LinksLost<'a>,
    losses: LossesTold,
}

impl<'a> ReaderTelling<'a> {
    pub(super) fn of(run: &'a Run, reading: &'a PageReading, hear: &'a (dyn Fn(Heard) + Sync)) -> Self {
        let (heard, links) = (run.collection.clock().now(), LinksLost::of(reading, hear));
        Self { run, reading, hear, heard, links, losses: LossesTold::default() }
    }

    pub(super) fn note_loss(&self, fault: &WorkerFault) {
        self.links.note(fault);
    }

    pub(super) fn tell_losses(&mut self, most_lost: u32) {
        self.losses.note(self.links.told(most_lost));
        self.losses.fresh(Heard::PageLosses).into_iter().for_each(self.hear);
    }

    pub(super) fn tell_pages(&mut self) {
        let now = self.run.collection.clock().now();
        if now.since(self.heard) < HEARD_EVERY {
            return;
        }
        self.heard = now;
        let documents = self.run.collection.snapshot().manifest().listed.documents;
        let PagesToGo { left, finished } = self.reading.holds.pages();
        (self.hear)(Heard::Pages(PagesAtWork { finished, held: HeldBack { documents, pages_left: left } }));
    }
}
