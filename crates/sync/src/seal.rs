use std::sync::atomic::Ordering;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_index::segment::built;
use sift_sched::chain::Emit;

use crate::merge::TIER_BITS;
use crate::plan::{SWELL_FROM, SWELL_MORE_FROM};
use crate::run::{Pending, Run, send};
use crate::work::{Ready, Word, Work};

pub(crate) fn crowd(run: &Run) -> usize {
    let live = run.collection.snapshot().manifest().segments.len();
    live.saturating_add(run.unpublished.load(Ordering::SeqCst))
}

pub(crate) fn gather(run: &Run, ready: Vec<Ready>, emit: &mut Emit<Work>) {
    let mut pending = locked(&run.pending);
    if ready.iter().all(|item| item.draft.is_none()) {
        locked(&run.done).entries.extend(ready.into_iter().map(|item| item.entry));
    } else {
        pending.rows = pending.rows.saturating_add(ready.iter().map(rows).fold(0, usize::saturating_add));
        pending.bytes = pending.bytes.saturating_add(ready.iter().map(Ready::held).fold(0, u64::saturating_add));
        pending.ready.extend(ready);
    }
    if sealing(run, &pending) {
        let batch = std::mem::take(&mut *pending);
        run.unpublished.fetch_add(1, Ordering::SeqCst);
        send(run, emit, Word::Build(batch.ready), batch.bytes);
    }
}

fn rows(item: &Ready) -> usize {
    item.draft.as_ref().map_or(0, |draft| draft.cuts.len())
}

fn sealing(run: &Run, pending: &Pending) -> bool {
    let crowd = crowd(run);
    let tiers = u32::from(crowd >= SWELL_FROM).saturating_add(u32::from(crowd >= SWELL_MORE_FROM));
    let larger = 1_usize.checked_shl(TIER_BITS.saturating_mul(tiers)).unwrap_or(usize::MAX);
    let wanted = run.plan.segment_rows.saturating_mul(larger);
    pending.rows >= wanted || pending.bytes >= run.plan.segment_bytes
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
