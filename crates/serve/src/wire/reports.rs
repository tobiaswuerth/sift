use std::time::Duration;

use sift_engine::reply::{PagesWaiting, SyncPhase, Synced};
use sift_sched::chain::{StageReport, Tally};
use sift_sync::WORD_STAGES;
use sift_sync::encode::MEANING_STAGES;
use sift_sync::report::{Dropped, LongFile, Loss, Skipped};

use crate::wire::bodies::{DroppedBody, LongFileBody, LostBody, SkippedBody, StageBody, SyncReportBody};
use crate::wire::paging::{waiting, waiting_body};
use crate::wire::phases::{phase, said};

const SAID_FAILED: &str = "failed";
const SAID_DONE: &str = "done";
const MILLIS_PER_SECOND: f64 = 1_000.0;
const TENTHS_OF_MILLIS_PER_SECOND: f64 = 10_000.0;

fn state_of(synced: &Synced) -> &'static str {
    if synced.fault.is_some() {
        return SAID_FAILED;
    }
    if matches!(synced.phase, SyncPhase::Merging | SyncPhase::Done) {
        return SAID_DONE;
    }
    said(synced.phase).unwrap_or(SAID_DONE)
}

pub(crate) fn skipped_bodies(list: &[Skipped]) -> Vec<SkippedBody> {
    list.iter().map(|each| SkippedBody { path: each.path.clone(), reason: each.reason.clone() }).collect()
}

pub(crate) fn skipped_entries(list: Vec<SkippedBody>) -> Vec<Skipped> {
    list.into_iter().map(|each| Skipped { path: each.path, reason: each.reason }).collect()
}

pub(crate) fn reported(synced: &Synced) -> SyncReportBody {
    let lost = synced.lost.iter().map(|each| LostBody { path: each.path.clone(), reason: each.reason.clone() });
    let dropped =
        synced.dropped_fields.iter().map(|each| DroppedBody { path: each.path.clone(), field: each.field.clone() });
    let long = synced.long_files.iter().map(|each| LongFileBody { path: each.path.clone(), turns: each.turns });
    SyncReportBody {
        name: synced.name.clone(),
        state: state_of(synced).to_owned(),
        added: synced.added,
        changed: synced.changed,
        removed: synced.removed,
        unchanged: synced.unchanged,
        skipped: synced.skipped,
        skipped_files: if synced.skipped > 0 { skipped_bodies(&synced.skipped_files) } else { Vec::new() },
        passages: synced.passages,
        encoded: synced.encoded,
        restarts: synced.restarts,
        retaken: synced.retaken,
        numberless: synced.numberless,
        numberless_files: skipped_bodies(&synced.numberless_files),
        failed: if synced.failures > 0 { skipped_bodies(&synced.failed) } else { Vec::new() },
        failures: synced.failures,
        lost: if synced.losses > 0 { lost.collect() } else { Vec::new() },
        losses: synced.losses,
        dropped: synced.dropped,
        dropped_fields: dropped.collect(),
        long_files: long.collect(),
        fault: synced.fault.clone(),
        note: synced.note.clone(),
        pages: (synced.pages != PagesWaiting::default()).then(|| waiting_body(&synced.pages)),
        elapsed_ms: synced.elapsed_ms,
    }
}

pub(crate) fn synced(body: SyncReportBody) -> Synced {
    let running = phase(&body.state).filter(|phase| *phase != SyncPhase::Merging);
    Synced {
        name: body.name,
        phase: running.unwrap_or(SyncPhase::Done),
        added: body.added,
        changed: body.changed,
        removed: body.removed,
        unchanged: body.unchanged,
        skipped: body.skipped,
        skipped_files: skipped_entries(body.skipped_files),
        passages: body.passages,
        encoded: body.encoded,
        restarts: body.restarts,
        retaken: body.retaken,
        numberless: body.numberless,
        numberless_files: skipped_entries(body.numberless_files),
        failed: skipped_entries(body.failed),
        failures: body.failures,
        lost: body.lost.into_iter().map(|each| Loss { path: each.path, reason: each.reason }).collect(),
        losses: body.losses,
        dropped: body.dropped,
        dropped_fields: body
            .dropped_fields
            .into_iter()
            .map(|each| Dropped { path: each.path, field: each.field })
            .collect(),
        long_files: body.long_files.into_iter().map(|each| LongFile { path: each.path, turns: each.turns }).collect(),
        fault: body.fault,
        note: body.note,
        pages: body.pages.as_ref().map_or_default(waiting),
        elapsed_ms: body.elapsed_ms,
    }
}

pub(crate) fn tenths(span: Duration) -> f64 {
    (span.as_secs_f64() * TENTHS_OF_MILLIS_PER_SECOND).round() / 10.0
}

fn spans(millis: f64) -> Duration {
    Duration::try_from_secs_f64(millis.max(0.0) / MILLIS_PER_SECOND).unwrap_or(Duration::MAX)
}

pub(crate) fn staged(stage: &StageReport) -> StageBody {
    StageBody {
        stage: stage.name.to_owned(),
        units: stage.tally.units,
        work_ms: tenths(stage.tally.work),
        busy_ms: tenths(stage.tally.busy),
        ready_ms: tenths(stage.tally.ready),
        starved_ms: tenths(stage.tally.starved),
        blocked_ms: tenths(stage.tally.blocked),
    }
}

pub(crate) fn stage(body: &StageBody) -> Option<StageReport> {
    let name = WORD_STAGES.iter().chain(&MEANING_STAGES).find(|known| **known == body.stage)?;
    let tally = Tally {
        units: body.units,
        work: spans(body.work_ms),
        busy: spans(body.busy_ms),
        ready: spans(body.ready_ms),
        starved: spans(body.starved_ms),
        blocked: spans(body.blocked_ms),
    };
    Some(StageReport { name, tally })
}
