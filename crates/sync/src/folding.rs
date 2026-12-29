use std::collections::HashSet;
use std::sync::Arc;

use sift_core::held::locked;
use sift_index::snapshot::Snapshot;
use sift_sched::chain::{Chain, Emit};
use sift_store::failure::Failure;

use crate::fold::{Fold, room};
use crate::merge::{Fate, Limits, MERGE_FAN, PRESSURE_FAN, due_join, due_merge, fate};
use crate::pass::{awaits_vectors, unattached};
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
    let busy = |id: u64| {
        locked(&run.fixed).contains(&id) || run.encoding.as_ref().is_some_and(|pass| awaits_vectors(pass, id))
    };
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
    let Some(fold) = fitting(run, &snapshot, folding)? else { return Ok(None) };
    let at_once: Vec<Fold> = folding.iter().chain(std::iter::once(&fold)).cloned().collect();
    if room(&run.collection, &snapshot, &at_once, run.ledger.promised())?.is_some() {
        return Ok(None);
    }
    *folding = at_once;
    Ok(Some(fold))
}

fn fitting(run: &Run, snapshot: &Snapshot, folding: &[Fold]) -> Result<Option<Fold>, Failure> {
    let (mut without_room, mut waiting) = (HashSet::new(), None);
    let fitting = loop {
        let Some(fold) = chosen(run, snapshot, folding, &without_room) else { break None };
        let Some(short) = room(&run.collection, snapshot, std::slice::from_ref(&fold), run.ledger.promised())? else {
            break Some(fold);
        };
        without_room.extend(fold.segments());
        waiting.get_or_insert(short);
    };
    let short_of_room = waiting.is_some();
    *locked(&run.waited) = waiting;
    if fitting.is_some() || !short_of_room {
        return Ok(fitting);
    }
    let taken = with_the_model(run, busy(run, snapshot, folding));
    let Some(fold) = pressed(run, snapshot, &taken) else { return Ok(None) };
    let short = room(&run.collection, snapshot, std::slice::from_ref(&fold), run.ledger.promised())?;
    Ok(short.is_none().then_some(fold))
}

fn most_folds(run: &Run) -> usize {
    let crowded = crowd(run).saturating_sub(SWELL_FROM) / MERGE_FAN;
    STEADY_FOLDS.saturating_add(crowded).min(run.folds)
}

fn busy(run: &Run, snapshot: &Snapshot, folding: &[Fold]) -> HashSet<u64> {
    let mut busy = locked(&run.fixed).clone();
    busy.extend(folding.iter().flat_map(Fold::segments));
    let resting = locked(&run.resting);
    busy.extend(snapshot.parts().iter().filter(|part| resting.on_dead(part)).map(|part| part.opened.id));
    busy
}

fn with_the_model(run: &Run, mut busy: HashSet<u64>) -> HashSet<u64> {
    busy.extend(run.encoding.as_deref().map_or_else(Vec::new, unattached));
    busy
}

fn pressed(run: &Run, snapshot: &Snapshot, taken: &HashSet<u64>) -> Option<Fold> {
    let limits = Limits { fan: PRESSURE_FAN, ..Limits::default() };
    if crowd(run) > MOST_LIVE { due_merge(snapshot, &|id| taken.contains(&id), limits) } else { None }
}

fn chosen(run: &Run, snapshot: &Snapshot, folding: &[Fold], without_room: &HashSet<u64>) -> Option<Fold> {
    let mut busy = busy(run, snapshot, folding);
    busy.extend(without_room);
    let taken = with_the_model(run, busy.clone());
    let joined = |passed: &HashSet<u64>| {
        if folding.len() < STEADY_FOLDS { due_join(snapshot, &|id| passed.contains(&id)) } else { None }
    };
    let merge = due_merge(snapshot, &|id| taken.contains(&id), Limits::default());
    merge.or_else(|| joined(&taken)).or_else(|| pressed(run, snapshot, &taken)).or_else(|| joined(&busy))
}
