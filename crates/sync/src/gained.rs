use std::sync::atomic::Ordering;

use sift_core::held::locked;
use sift_store::failure::Failure;

use crate::changes::Changes;
use crate::held_counted::{HoldsCounting, held_counted};
use crate::holding::count_pages;
use crate::naming::VectorlessFound;
use crate::pass::{recalled_for, restarts};
use crate::publish::changed;
use crate::report::{HeldBack, PagesEntered, ReadingTold, Report};
use crate::run::{Run, drawing};

pub(crate) const COUNTED_AT_ONCE: usize = 64;

pub(crate) fn told_so_far(run: &Run) -> Result<ReadingTold, Failure> {
    let documents = run.collection.snapshot().manifest().listed.documents;
    if documents == 0 && run.reading.is_none() {
        return Ok(ReadingTold::default());
    }
    let Some(reading) = &run.reading else {
        let held = held_counted(&run.collection, &HoldsCounting { by: None, drawing: drawing(run), until: None })?.held;
        return Ok(ReadingTold { held, ..ReadingTold::default() });
    };
    let at_most = count_pages(run, reading, COUNTED_AT_ONCE)?;
    let pages_left = if documents == 0 { 0 } else { reading.holds.pages().left };
    let told = locked(&reading.told).clone();
    Ok(ReadingTold { held: HeldBack { documents, pages_left }, at_most, ..told })
}

pub(crate) fn told_at_the_end(run: &Run) -> Result<ReadingTold, Failure> {
    loop {
        let told = told_so_far(run)?;
        if !told.at_most {
            return Ok(told);
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Gained {
    pub(crate) changes: Changes,
    encoded: u64,
    restarts: u64,
    retaken: u64,
    vectorless: VectorlessFound,
    entered: PagesEntered,
}

impl Gained {
    pub(crate) fn with(&self, run: &Run) -> Self {
        let (changes, entered) = (changed(run), self.entered.plus(entered_in(run)));
        let lost = run.reading.as_ref().map_or(0, |reading| reading.links_lost.load(Ordering::SeqCst));
        let kept = Self { changes, entered, restarts: self.restarts.saturating_add(lost), ..self.clone() };
        let Some(pass) = &run.encoding else { return kept };
        let mut vectorless = self.vectorless.clone();
        vectorless.gather(locked(&pass.naming).told());
        Self {
            encoded: self.encoded.saturating_add(pass.count()),
            restarts: kept.restarts.saturating_add(restarts(pass)),
            retaken: self.retaken.saturating_add(pass.retaken.load(Ordering::SeqCst)),
            vectorless,
            ..kept
        }
    }

    pub(crate) fn told(&self, run: &Run, report: Report) -> Report {
        let failed = run.encoding.as_ref().and_then(|pass| pass.failed());
        Report {
            encoded: self.encoded,
            restarts: self.restarts,
            retaken: self.retaken,
            numberless: self.vectorless.count(),
            numberless_files: self.vectorless.files(),
            recalled: failed.as_ref().and_then(recalled_for),
            meaning: failed.map(|stopped| stopped.to_string()),
            reading: ReadingTold { entered: self.entered, ..report.reading },
            ..report
        }
    }
}

fn entered_in(run: &Run) -> PagesEntered {
    run.reading.as_ref().map_or_default(|reading| locked(&reading.told).entered)
}
