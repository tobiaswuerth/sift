use std::sync::Arc;

use sift_core::held::locked;
use sift_index::snapshot::Snapshot;
use sift_sched::chain::{Chain, Emit};
use sift_store::failure::Failure;

use crate::merge::{Fate, Fold, Limits, MERGE_FAN, PRESSURE_FAN, due_join, due_merge, fate, room};
use crate::pass::{held, holding};
use crate::plan::{MOST_LIVE, STEADY_FOLDS, SWELL_FROM};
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
    let ended = fate(&run.collection, fold, &busy, &run.resting);
    let mut folding = locked(&run.folding);
    folding.retain(|held| held != fold);
    let further = ended.and_then(|fate| {
        if fate == Fate::Refused {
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
    if folding.len() >= most_folds(run) || run.stopped() {
        return Ok(None);
    }
    let snapshot = run.collection.snapshot();
    let Some(fold) = chosen(run, &snapshot, folding) else { return Ok(None) };
    if let Some(waiting) = room(&run.collection, &snapshot, std::slice::from_ref(&fold))? {
        locked(&run.waited).get_or_insert(waiting);
        return Ok(None);
    }
    folding.push(fold.clone());
    if room(&run.collection, &snapshot, folding)?.is_some() {
        folding.pop();
        return Ok(None);
    }
    Ok(Some(fold))
}

fn most_folds(run: &Run) -> usize {
    let crowded = crowd(run).saturating_sub(SWELL_FROM) / MERGE_FAN;
    STEADY_FOLDS.saturating_add(crowded).min(run.folds)
}

fn chosen(run: &Run, snapshot: &Snapshot, folding: &[Fold]) -> Option<Fold> {
    let mut busy = locked(&run.fixed).clone();
    busy.extend(folding.iter().flat_map(Fold::segments));
    let resting = locked(&run.resting);
    busy.extend(snapshot.parts().iter().filter(|part| resting.on_dead(part)).map(|part| part.opened.id));
    drop(resting);
    let with_the_model = run.encoding.as_deref().map_or_else(Vec::new, held);
    let taken = |id: u64| busy.contains(&id) || with_the_model.contains(&id);
    let joined = |passed: &dyn Fn(u64) -> bool| {
        if folding.len() < STEADY_FOLDS { due_join(snapshot, passed) } else { None }
    };
    let pressed = || {
        let limits = Limits { fan: PRESSURE_FAN, ..Limits::default() };
        if crowd(run) > MOST_LIVE { due_merge(snapshot, &taken, limits) } else { None }
    };
    let merge = due_merge(snapshot, &taken, Limits::default());
    merge.or_else(|| joined(&taken)).or_else(pressed).or_else(|| joined(&|id| busy.contains(&id)))
}
