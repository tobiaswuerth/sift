use std::sync::Arc;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_index::snapshot::Snapshot;
use sift_sched::chain::{Chain, Emit};
use sift_store::failure::Failure;

use crate::merge::{Fold, Limits, PRESSURE_FAN, due, due_join, folded, room};
use crate::pass::{held, holding};
use crate::plan::{MOST_FOLDS, MOST_LIVE};
use crate::run::{Run, encoding_stopped};
use crate::seal::crowd;
use crate::work::Work;

pub(crate) const MERGE: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flying {
    Nothing,
    Joins,
    Merges,
}

pub(crate) fn flying(run: &Run) -> Flying {
    let folding = locked(&run.folding);
    if folding.is_empty() {
        return Flying::Nothing;
    }
    if merging(&folding) { Flying::Merges } else { Flying::Joins }
}

fn merging(folding: &[Fold]) -> bool {
    folding.iter().any(|fold| matches!(fold, Fold::Merge(_)))
}

pub(crate) fn begin_folds(chain: &Arc<Chain<Work>>, run: &Run) -> Result<(), Failure> {
    let mut folding = locked(&run.folding);
    while let Some(fold) = next(run, &mut folding)? {
        chain.feed(MERGE, Work::Fold(fold), 1);
    }
    Ok(())
}

pub(crate) fn finish_fold(run: &Run, fold: &Fold, emit: &mut Emit<Work>) {
    let busy =
        |id: u64| locked(&run.fixed).contains(&id) || run.encoding.as_ref().is_some_and(|pass| holding(pass, id));
    let folded = folded(&run.collection, fold, &busy);
    let mut folding = locked(&run.folding);
    folding.retain(|held| held != fold);
    let further = folded.and_then(|published| {
        if !published {
            locked(&run.fixed).extend(fold.segments());
        }
        if encoding_stopped(run) { Ok(None) } else { next(run, &mut folding) }
    });
    match further {
        Ok(Some(further)) => emit.again(Work::Fold(further), 1),
        Ok(None) => {}
        Err(failure) => run.stop(failure),
    }
    if matches!(fold, Fold::Merge(_)) && !merging(&folding) {
        emit.rouse();
    }
}

fn next(run: &Run, folding: &mut Vec<Fold>) -> Result<Option<Fold>, Failure> {
    if wide(folding.len()) >= MOST_FOLDS || run.stopped() {
        return Ok(None);
    }
    let snapshot = run.collection.snapshot();
    let Some(fold) = chosen(run, &snapshot, folding) else { return Ok(None) };
    if let Some(waiting) = room(&run.collection, &snapshot, &fold)? {
        locked(&run.waited).get_or_insert(waiting);
        return Ok(None);
    }
    folding.push(fold.clone());
    Ok(Some(fold))
}

fn chosen(run: &Run, snapshot: &Snapshot, folding: &[Fold]) -> Option<Fold> {
    let mut busy = locked(&run.fixed).clone();
    busy.extend(folding.iter().flat_map(Fold::segments));
    let with_the_model = run.encoding.as_deref().map_or_else(Vec::new, held);
    let taken = |id: u64| busy.contains(&id) || with_the_model.contains(&id);
    let pressed = || {
        let limits = Limits { fan: PRESSURE_FAN, ..Limits::default() };
        if crowd(run) > MOST_LIVE { due(snapshot, &taken, limits) } else { None }
    };
    due(snapshot, &taken, Limits::default()).or_else(pressed).or_else(|| due_join(snapshot, &|id| busy.contains(&id)))
}
