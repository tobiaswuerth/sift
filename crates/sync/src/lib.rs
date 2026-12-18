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
use sift_core::passages::Policy;
use sift_index::collection::Collection;
use sift_sched::chain::{Chain, Report as Stage};
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::publish::{Tally, published};
use crate::run::Run;
use crate::source::Source;
use crate::stages::{INDEX, Work, stages};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub policy: Policy,
    pub segment_rows: usize,
    pub every: Duration,
    pub rooms: [u64; 5],
    pub source: String,
}

pub const ROOMS: [u64; 5] = [1 << 12, 1 << 8, 1 << 16, 256 << 20, 512 << 20];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
    pub unchanged: u64,
    pub skipped: u64,
    pub passages: u64,
    /// The first documents by path that could not be read, with the reason; `failures` counts them all.
    pub failed: Vec<(String, String)>,
    pub failures: u64,
    pub stages: Vec<Stage>,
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

fn drained(chain: &Chain<Work>, run: &Run) -> Result<Tally, Failure> {
    let mut tally = Tally::default();
    while !chain.wait_dry(run.plan.every) {
        tally = summed(tally, published(run, false)?);
    }
    let rest = std::mem::take(&mut *locked(&run.pending));
    if !rest.ready.is_empty() {
        chain.feed(INDEX, Work::Build(rest.ready), rest.bytes);
    }
    while !chain.wait_dry(run.plan.every) {}
    Ok(summed(tally, published(run, true)?))
}

const fn summed(one: Tally, other: Tally) -> Tally {
    Tally { added: one.added + other.added, changed: one.changed + other.changed, removed: one.removed + other.removed }
}
