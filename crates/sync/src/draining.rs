use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_sched::chain::{Chain, dry, wait_roused};
use sift_store::failure::Failure;

use crate::asked_again::Asks;
use crate::attach::{attach, forget_withheld, name_withheld};
use crate::changes::Round;
use crate::feed::{AHEAD, Due, feed_due, owing};
use crate::folding::{Flying, begin_folds, flying};
use crate::hold_queue::at_rest;
use crate::holding::note_other_holds;
use crate::merge::{Fold, joins};
use crate::page_reading::PageReading;
use crate::pass::{Pass, release, unattached};
use crate::publish::publish;
use crate::report::{Heard, ReadingsSoFar, Skipped};
use crate::run::{Failed, Run, ask_work, encoding_stopped, let_begun_go, quiet, viewed};
use crate::stages::INDEX;
use crate::standing::spare_documents;
use crate::telling::SyncTelling;
use crate::work::{Word, Work};

pub(crate) struct Draining<'a> {
    chain: &'a Arc<Chain<Work>>,
    run: &'a Arc<Run>,
    telling: SyncTelling<'a>,
    step: Phased,
    woken: Woken,
    flying: Flying,
    reads: bool,
    pages_alone: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Carried {
    ToTheEnd,
    UntilPagesWait,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phased {
    Waiting,
    Settled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Woken {
    ByNews,
    ByTheSpan,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadingLeft {
    Nothing,
    Pages,
    Fed,
}

impl<'a> Draining<'a> {
    pub(crate) const fn of(chain: &'a Arc<Chain<Work>>, run: &'a Arc<Run>, telling: SyncTelling<'a>) -> Self {
        let (step, woken, flying) = (Phased::Waiting, Woken::ByNews, Flying::Nothing);
        Self { chain, run, telling, step, woken, flying, reads: false, pages_alone: false }
    }

    pub(crate) const fn begin_reading(&mut self) {
        self.reads = true;
    }

    pub(crate) fn carry(&mut self) -> Result<Carried, Failure> {
        while !pages_wait(self) {
            self.woken = await_work(self);
            if broke(self.chain, self.run) {
                return Ok(Carried::ToTheEnd);
            }
            self.tend()?;
            if self.step == Phased::Waiting && self.words()? {
                continue;
            }
            let left = self.read_on()?;
            if left == ReadingLeft::Fed {
                continue;
            }
            if !encoding_stopped(self.run) {
                begin_folds(self.chain, self.run)?;
            }
            self.flying = flying(self.run);
            if self.finish(left)? {
                return self.close().map(|()| Carried::ToTheEnd);
            }
        }
        Ok(Carried::UntilPagesWait)
    }

    fn read_on(&self) -> Result<ReadingLeft, Failure> {
        let reading = self.run.reading.as_ref().filter(|_| self.reads && self.step != Phased::Waiting);
        let Some(reading) = reading.filter(|_| !self.run.stopped()) else { return Ok(ReadingLeft::Nothing) };
        let over = read_out(self.run, reading);
        let due = span_is_over(self, reading) || over;
        if due && feed_rest(self.chain, self.run) {
            return Ok(ReadingLeft::Fed);
        }
        if due || !locked(&self.run.done).sealed.is_empty() {
            self.publish(Round::Late)?;
        }
        Ok(if over && at_rest(&reading.holds) { ReadingLeft::Nothing } else { ReadingLeft::Pages })
    }

    fn tend(&self) -> Result<(), Failure> {
        self.telling.hear(Heard::Stages(self.chain.report()));
        let Some(pass) = &self.run.encoding else { return Ok(()) };
        let landed = dry(self.chain);
        let complete = attach(pass)?;
        release(pass, &if landed && !pass.stopped() { unattached(pass) } else { complete });
        if pass.stopped() {
            forget_withheld(pass)?;
            let_unattached_go(self.run, pass);
        }
        feed_more(self.run, self.chain, if self.step == Phased::Settled { Asks::Again } else { Asks::First });
        Ok(())
    }

    fn words(&mut self) -> Result<bool, Failure> {
        if !quiet(self.run) {
            self.publish(Round::Midway)?;
            begin_folds(self.chain, self.run)?;
            return Ok(true);
        }
        if feed_rest(self.chain, self.run) {
            return Ok(true);
        }
        if !self.run.stopped() {
            spare_documents(self.run);
            self.publish(Round::Final)?;
            note_other_holds(self.run);
        }
        self.run.reading.iter().for_each(|reading| reading.mailbox.meet_all_files());
        self.step = Phased::Settled;
        Ok(false)
    }

    fn publish(&self, round: Round) -> Result<(), Failure> {
        let read_out = self.run.reading.as_ref().is_some_and(|reading| reading.mailbox.closed());
        publish(self.run, round)?;
        feed_more(self.run, self.chain, Asks::First);
        if read_out {
            self.telling.hear(Heard::Readings(ReadingsSoFar::InTheStore));
        }
        Ok(())
    }

    fn finish(&mut self, left: ReadingLeft) -> Result<bool, Failure> {
        let settled = self.step == Phased::Settled && !self.telling.has_told_words();
        if settled && quiet(self.run) && self.flying != Flying::Merges {
            self.telling.tell_words()?;
        }
        if pages_wait(self) {
            return Ok(false);
        }
        if works(self) {
            if left == ReadingLeft::Pages {
                self.telling.tell_meaning()?;
            }
            return Ok(false);
        }
        if left == ReadingLeft::Pages && !std::mem::replace(&mut self.pages_alone, true) {
            self.close()?;
            let_begun_go(self.run);
            self.run.collection.files().sweep()?;
            self.telling.tell_all_but_pages()?;
        }
        Ok(left == ReadingLeft::Nothing)
    }

    fn close(&self) -> Result<(), Failure> {
        let Some(pass) = &self.run.encoding else { return Ok(()) };
        if self.run.stopped() {
            return Ok(());
        }
        let complete = attach(pass)?;
        release(pass, &complete);
        if pass.stopped() {
            return Ok(());
        }
        if unlisted(&viewed(self.run).failed).is_none() {
            name_withheld(pass)?;
        }
        joins(&self.run.collection)
    }
}

fn works(draining: &Draining<'_>) -> bool {
    let Draining { chain, run, telling, flying, .. } = draining;
    let snapshot = run.collection.snapshot();
    let encodes = || run.encoding.as_ref().is_some_and(|pass| owing(pass, &snapshot));
    !telling.has_told_words() || *flying != Flying::Nothing || !dry(chain) || encodes()
}

fn let_unattached_go(run: &Run, pass: &Pass) {
    let snapshot = run.collection.snapshot();
    let waiting = unattached(pass);
    let with_vectors = |id: u64| snapshot.parts().iter().any(|part| part.opened.id == id && !part.vectors.is_empty());
    let kept: Vec<u64> = waiting.iter().copied().filter(|id| with_vectors(*id)).collect();
    let dropped: Vec<u64> = waiting.iter().copied().filter(|id| !kept.contains(id)).collect();
    locked(&run.fixed).extend(kept);
    release(pass, &dropped);
}

fn pages_wait(draining: &Draining<'_>) -> bool {
    let Draining { run, reads, .. } = draining;
    !reads && !run.stopped() && run.reading.as_ref().is_some_and(|reading| reading.holds.any_waits())
}

fn read_out(run: &Run, reading: &PageReading) -> bool {
    at_rest(&reading.holds) && quiet(run)
}

fn span_is_over(draining: &Draining<'_>, reading: &PageReading) -> bool {
    let asked = quiet(draining.run) && reading.asks_to_write.swap(false, Ordering::SeqCst);
    asked || draining.woken == Woken::ByTheSpan
}

fn await_work(draining: &Draining<'_>) -> Woken {
    let Draining { chain, run, step, reads, pages_alone, .. } = draining;
    let beside_the_reading = *reads && *step == Phased::Settled && (*pages_alone || !dry(chain));
    if beside_the_reading && !wait_roused(chain, run.plan.every) {
        return Woken::ByTheSpan;
    }
    if !beside_the_reading {
        chain.wait_dry(run.plan.every);
    }
    Woken::ByNews
}

pub(crate) fn unlisted(failed: &Failed) -> Option<&Skipped> {
    failed.kept.iter().find(|skipped| skipped.path.is_empty())
}

pub(crate) fn feed_more(run: &Run, chain: &Arc<Chain<Work>>, left_out: Asks) {
    let Some(pass) = &run.encoding else { return };
    let Some(encoder) = pass.encoder().filter(|_| !pass.stopped()) else { return };
    let folding = locked(&run.folding);
    let taken = |id: u64| folding.iter().any(|fold| matches!(fold, Fold::Merge(ids) if ids.contains(&id)));
    let reach = wide(run.plan.segment_rows).saturating_mul(AHEAD);
    let snapshot = run.collection.snapshot();
    feed_due(pass, chain, &Due { snapshot: &snapshot, encoder: &encoder, taken: &taken, reach, left_out });
}

fn feed_rest(chain: &Arc<Chain<Work>>, run: &Run) -> bool {
    let rest = std::mem::take(&mut *locked(&run.pending));
    if rest.ready.is_empty() {
        return false;
    }
    ask_work(run);
    run.unpublished.fetch_add(1, Ordering::SeqCst);
    chain.feed(INDEX, Work::Word(Word::Build(rest.ready)), rest.bytes);
    true
}

fn broke(chain: &Chain<Work>, run: &Run) -> bool {
    let Some(reason) = chain.broken() else { return false };
    let path = PathBuf::from(&run.plan.source);
    run.stop(Failure::Refused { path, reason: format!("the sync stopped on an internal error: {reason}") });
    true
}
