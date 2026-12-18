pub mod convert;
pub mod folder;
pub mod meaning;
pub mod merge;
mod publish;
pub mod records;
mod run;
pub mod source;
mod stages;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::passages::Policy;
use sift_index::collection::Collection;
use sift_sched::chain::{Chain, StageReport};
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::merge::{Fold, due};
use crate::publish::{Changes, publish};
use crate::run::Run;
use crate::source::Source;
pub use crate::stages::WORD_STAGES;
use crate::stages::{INDEX, MERGE, Work, stages};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub policy: Policy,
    pub segment_rows: usize,
    pub every: Duration,
    pub rooms: [u64; 6],
    pub source: String,
}

pub const ROOMS: [u64; 6] = [1 << 12, 1 << 8, 1 << 16, 256 << 20, 512 << 20, MOST_FOLDS];

const MOST_FOLDS: u64 = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
    pub unchanged: u64,
    pub skipped: u64,
    pub passages: u64,
    pub failed: Vec<(String, String)>,
    pub failures: u64,
    pub stages: Vec<StageReport>,
    pub elapsed: Duration,
}

pub fn sync(pool: &Pool, collection: &Arc<Collection>, source: Arc<dyn Source>, plan: Plan) -> Result<Report, Failure> {
    let started = collection.clock().now();
    let run = Arc::new(Run::new(source, Arc::clone(collection), plan));
    let chain = pool.chain(stages(&run));
    chain.feed(0, Work::Folder(String::new()), 1);
    let tally = drained(&chain, &run);
    pool.release(&chain);
    if let Some(reason) = chain.broken() {
        let path = PathBuf::from(&run.plan.source);
        run.stop(Failure::Refused { path, reason: format!("the sync stopped on an internal error: {reason}") });
    }
    let (failed, fault) = run.ended();
    let tally = fault.map_or(tally, Err)?;
    if let Some((_, reason)) = failed.kept.iter().find(|(path, _)| path.is_empty()) {
        let reason = format!("its folder could not be listed, so nothing was changed: {reason}");
        return Err(Failure::Refused { path: run.plan.source.clone().into(), reason });
    }
    Ok(Report {
        added: tally.added,
        changed: tally.changed,
        removed: tally.removed,
        unchanged: run.counts.unchanged.load(Ordering::Relaxed),
        skipped: run.counts.skipped.load(Ordering::Relaxed),
        passages: run.counts.passages.load(Ordering::Relaxed),
        failures: failed.count,
        failed: failed.kept.into_iter().collect(),
        stages: chain.report(),
        elapsed: collection.clock().now().since(started),
    })
}

fn drained(chain: &Chain<Work>, run: &Run) -> Result<Changes, Failure> {
    let mut tally = Changes::default();
    while !chain.wait_dry(run.plan.every) {
        tally = summed(tally, publish(run, false)?);
        folds(chain, run);
    }
    let rest = std::mem::take(&mut *locked(&run.pending));
    if !rest.ready.is_empty() {
        chain.feed(INDEX, Work::Build(rest.ready), rest.bytes);
    }
    while !chain.wait_dry(run.plan.every) {}
    let tally = summed(tally, publish(run, true)?);
    while folds(chain, run) {
        while !chain.wait_dry(run.plan.every) {}
    }
    Ok(tally)
}

fn folds(chain: &Chain<Work>, run: &Run) -> bool {
    let snapshot = run.collection.snapshot();
    let mut folding = locked(&run.folding);
    while wide(folding.len()) < MOST_FOLDS && !run.stopped() {
        let mut busy = locked(&run.fixed).clone();
        busy.extend(folding.iter().flat_map(Fold::segments));
        let Some(fold) = due(&snapshot, &|id| busy.contains(&id)) else { break };
        folding.push(fold.clone());
        chain.feed(MERGE, Work::Fold(fold), 1);
    }
    !folding.is_empty()
}

const fn summed(one: Changes, other: Changes) -> Changes {
    Changes {
        added: one.added + other.added,
        changed: one.changed + other.changed,
        removed: one.removed + other.removed,
    }
}
