use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::Moment;
use sift_index::scan::covered;
use sift_sched::chain::Chain;
use sift_store::failure::Failure;

use crate::changes::Changes;
use crate::gained::{Gained, told_so_far};
use crate::pass::Pass;
use crate::publish::changed;
use crate::report::{Heard, Loss, MOST_NAMED, ReadingTold, Report};
use crate::run::{Ended, Run, viewed};
use crate::work::Work;

pub(crate) struct SyncListener<'a> {
    pub(crate) hear: &'a (dyn Fn(Heard) + Sync),
    pub(crate) started: Moment,
    pub(crate) gained: &'a Mutex<Gained>,
}

pub(crate) struct SyncTelling<'a> {
    pub(crate) run: &'a Run,
    pub(crate) chain: &'a Chain<Work>,
    pub(crate) listener: &'a SyncListener<'a>,
    pub(crate) told: WordsTold,
}

pub(crate) enum WordsTold {
    NotYet,
    With { segments: Vec<u64> },
    AndTheMeaning,
}

impl SyncTelling<'_> {
    pub(crate) fn hear(&self, heard: Heard) {
        (self.listener.hear)(heard);
    }

    pub(crate) const fn has_told_words(&self) -> bool {
        !matches!(self.told, WordsTold::NotYet)
    }

    pub(crate) fn tell_words(&mut self) -> Result<(), Failure> {
        let ended = viewed(self.run);
        if ended.fault.is_none() {
            let reading = told_so_far(self.run)?;
            self.hear(Heard::Words(Box::new(report_of(self.run, self.chain, self.listener, &ended, reading))));
        }
        let segments = self.run.collection.snapshot().parts().iter().map(|part| part.opened.id).collect();
        self.told = WordsTold::With { segments };
        Ok(())
    }

    pub(crate) fn tell_meaning(&mut self) -> Result<(), Failure> {
        let WordsTold::With { segments } = &self.told else { return Ok(()) };
        if have_meaning(self.run, segments) { self.tell_all_but_pages() } else { Ok(()) }
    }

    pub(crate) fn tell_all_but_pages(&mut self) -> Result<(), Failure> {
        if matches!(self.told, WordsTold::AndTheMeaning) {
            return Ok(());
        }
        self.told = WordsTold::AndTheMeaning;
        let (run, ended) = (self.run, viewed(self.run));
        let gained = locked(self.listener.gained).with(run);
        let report = report_of(run, self.chain, self.listener, &ended, told_so_far(run)?);
        self.hear(Heard::AllButPages(Box::new(gained.told(run, report))));
        Ok(())
    }
}

fn have_meaning(run: &Run, segments: &[u64]) -> bool {
    let snapshot = run.collection.snapshot();
    let encoded = |pass: &Arc<Pass>| {
        let whole = |id: &u64| {
            snapshot
                .parts()
                .iter()
                .any(|part| part.opened.id == *id && covered(&part.vectors) == part.opened.rows.count())
        };
        !pass.stopped() && segments.iter().all(whole)
    };
    run.encoding.as_ref().is_none_or(encoded)
}

pub(crate) fn report_of(
    run: &Run,
    chain: &Chain<Work>,
    telling: &SyncListener<'_>,
    ended: &Ended,
    reading: ReadingTold,
) -> Report {
    let begun_with = run.begun_with();
    let damaged = begun_with.damaged();
    let Changes { added, changed, removed, unchanged, passages, late } = changed(run);
    Report {
        added,
        changed,
        removed,
        unchanged,
        skipped: run.counts.skipped.load(Ordering::Relaxed),
        skipped_files: ended.skipped.clone(),
        passages,
        failed: ended.failed.kept.iter().cloned().collect(),
        failures: ended.failed.count,
        lost: named_losses(damaged),
        losses: wide(damaged.len()),
        dropped: ended.dropped,
        dropped_fields: ended.dropped_fields.clone(),
        long_files: ended.long_files.clone(),
        stages: chain.report(),
        waiting: locked(&run.waited).clone(),
        reading,
        entered_late: late,
        elapsed: run.collection.clock().now().since(telling.started),
        ..Report::default()
    }
}

fn named_losses(damaged: &[Failure]) -> Vec<Loss> {
    let mut named: Vec<Loss> = damaged.iter().filter_map(lost_of).collect();
    named.sort();
    named.truncate(MOST_NAMED);
    named
}

fn lost_of(failure: &Failure) -> Option<Loss> {
    let path = failure.unusable()?.to_string_lossy().into_owned();
    let reason = if matches!(failure, Failure::Missing(_)) { "is missing" } else { "is damaged" };
    Some(Loss { path, reason: reason.to_owned() })
}
