use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_index::collection::{Collection, retried};
use sift_sched::chain::Chain;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;

use crate::merge::{Fold, due, room};
use crate::plan::{MOST_FOLDS, Plan};
use crate::publish::{Changes, Round, publish};
use crate::report::Report;
use crate::run::{Ended, Run};
use crate::source::Source;
use crate::stages::{INDEX, MERGE, Work, stages};

struct Errand<'a> {
    pool: &'a Pool,
    collection: &'a Arc<Collection>,
    source: Arc<dyn Source>,
    plan: Plan,
}

pub fn sync(pool: &Pool, collection: &Arc<Collection>, source: Arc<dyn Source>, plan: Plan) -> Result<Report, Failure> {
    let errand = Errand { pool, collection, source, plan };
    let forsaken = |failure: &Failure| collection.turn().forsake(failure, collection.patient().deadline);
    retried(|| attempted(&errand), |ended| ended.as_ref().err().is_some_and(forsaken))
}

fn attempted(errand: &Errand<'_>) -> Result<Report, Failure> {
    let (pool, collection) = (errand.pool, errand.collection);
    let started = collection.clock().now();
    let run = Arc::new(Run::new(Arc::clone(&errand.source), Arc::clone(collection), errand.plan.clone()));
    let chain = pool.chain(stages(&run));
    chain.feed(0, Work::Folder(String::new()), 1);
    let tally = drained(&chain, &run);
    pool.release(&chain);
    let Ended { failed, fault, dropped, dropped_fields } = run.ended();
    let tally = fault.map_or(tally, Err)?;
    if let Some(unlisted) = failed.kept.iter().find(|skipped| skipped.path.is_empty()) {
        let reason = format!("its folder could not be listed, so nothing was changed: {}", unlisted.reason);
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
        dropped,
        dropped_fields,
        stages: chain.report(),
        waiting: locked(&run.waited).clone(),
        elapsed: collection.clock().now().since(started),
    })
}

fn drained(chain: &Chain<Work>, run: &Run) -> Result<Changes, Failure> {
    let mut tally = Changes::default();
    while !chain.wait_dry(run.plan.every) {
        tally = tally.plus(publish(run, Round::Midway)?);
        folds(chain, run)?;
    }
    let rest = std::mem::take(&mut *locked(&run.pending));
    if !rest.ready.is_empty() {
        chain.feed(INDEX, Work::Build(rest.ready), rest.bytes);
    }
    while !chain.wait_dry(run.plan.every) {}
    if broke(chain, run) {
        return Ok(tally);
    }
    let tally = tally.plus(publish(run, Round::Final)?);
    while !broke(chain, run) && folds(chain, run)? {
        while !chain.wait_dry(run.plan.every) {}
    }
    Ok(tally)
}

fn broke(chain: &Chain<Work>, run: &Run) -> bool {
    let Some(reason) = chain.broken() else { return false };
    let path = PathBuf::from(&run.plan.source);
    run.stop(Failure::Refused { path, reason: format!("the sync stopped on an internal error: {reason}") });
    true
}

fn folds(chain: &Chain<Work>, run: &Run) -> Result<bool, Failure> {
    let snapshot = run.collection.snapshot();
    let mut folding = locked(&run.folding);
    while wide(folding.len()) < MOST_FOLDS && !run.stopped() {
        let mut busy = locked(&run.fixed).clone();
        busy.extend(folding.iter().flat_map(Fold::segments));
        let Some(fold) = due(&snapshot, &|id| busy.contains(&id)) else { break };
        if let Some(waiting) = room(&run.collection, &snapshot, &fold)? {
            locked(&run.waited).get_or_insert(waiting);
            break;
        }
        folding.push(fold.clone());
        chain.feed(MERGE, Work::Fold(fold), 1);
    }
    Ok(!folding.is_empty())
}
