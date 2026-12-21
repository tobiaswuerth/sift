use std::sync::atomic::Ordering;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_index::segment::built;
use sift_sched::chain::Emit;

use crate::meaning;
use crate::merge::{Fold, TIER_BITS, folded};
use crate::plan::{SWELL_FROM, SWELL_MORE_FROM};
use crate::run::{Pending, Run, send};
use crate::work::{Ready, Word, Work};

pub(crate) fn crowd(run: &Run) -> usize {
    let live = run.collection.snapshot().manifest().segments.len();
    live.saturating_add(run.unpublished.load(Ordering::SeqCst))
}

pub(crate) fn gather(run: &Run, ready: Vec<Ready>, emit: &mut Emit<Work>) {
    let mut pending = locked(&run.pending);
    for item in ready {
        match &item.draft {
            Some(draft) => {
                pending.rows = pending.rows.saturating_add(draft.cuts.len());
                pending.bytes = pending.bytes.saturating_add(wide(draft.converted.text().len()));
                pending.ready.push(item);
            }
            None => run.note(item.entry),
        }
    }
    if sealing(run, &pending) {
        let batch = std::mem::take(&mut *pending);
        run.unpublished.fetch_add(1, Ordering::SeqCst);
        send(run, emit, Word::Build(batch.ready), batch.bytes);
    }
}

fn sealing(run: &Run, pending: &Pending) -> bool {
    let crowd = crowd(run);
    let tiers = u32::from(crowd >= SWELL_FROM).saturating_add(u32::from(crowd >= SWELL_MORE_FROM));
    let larger = 1_usize.checked_shl(TIER_BITS.saturating_mul(tiers)).unwrap_or(usize::MAX);
    let wanted = run.plan.segment_rows.saturating_mul(larger);
    let heavy = pending.bytes >= run.plan.segment_bytes;
    pending.rows >= run.plan.segment_rows && (pending.rows >= wanted || heavy)
}

pub(crate) fn index(run: &Run, batch: Vec<Ready>) {
    let mut entries = Vec::new();
    let mut drafts = Vec::new();
    for ready in batch {
        entries.push(ready.entry);
        drafts.extend(ready.draft);
    }
    let contents: Vec<ContentHash> = drafts.iter().map(|draft| draft.hash).collect();
    let id = run.collection.fresh();
    match built(&run.collection, id, drafts) {
        Ok(segment) => {
            run.counts.passages.fetch_add(u64::from(segment.rows), Ordering::Relaxed);
            if let Some(pass) = run.encoding.as_ref().filter(|_| segment.rows > 0) {
                meaning::hold(pass, segment.id);
            }
            let mut done = locked(&run.done);
            run.claims.seal(segment.id, &contents);
            done.sealed.push(segment);
            done.entries.extend(entries);
        }
        Err(failure) => {
            run.unpublished.fetch_sub(1, Ordering::SeqCst);
            run.stop(failure);
        }
    }
}

pub(crate) fn finish_fold(run: &Run, fold: &Fold) {
    let busy = |id: u64| {
        locked(&run.fixed).contains(&id) || run.encoding.as_ref().is_some_and(|pass| meaning::holding(pass, id))
    };
    match folded(&run.collection, fold, &busy) {
        Ok(true) => {}
        Ok(false) => locked(&run.fixed).extend(fold.segments()),
        Err(failure) => run.stop(failure),
    }
    locked(&run.folding).retain(|held| held != fold);
}
