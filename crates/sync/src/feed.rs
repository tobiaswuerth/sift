use std::cmp::Reverse;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::at;
use sift_encode::Encoder;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_sched::chain::Chain;

use crate::pass::{Encoded, Pass, feeding};
use crate::work::{Chunk, Work};

const UNIT_ROWS: u32 = 256;
pub(crate) const AHEAD: u64 = 16;

pub(crate) struct Due<'a> {
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) encoder: &'a Arc<dyn Encoder>,
    pub(crate) taken: &'a dyn Fn(u64) -> bool,
    pub(crate) reach: u64,
}

pub(crate) fn feed(pass: &Pass, chain: &Arc<Chain<Work>>, snapshot: &Snapshot, encoder: &Arc<dyn Encoder>) {
    let mut parts: Vec<&Part> = snapshot.parts().iter().filter(|part| owed(pass, part) > 0).collect();
    parts.sort_by_key(|part| part.opened.rows.count());
    prepare(&pass.done, &parts);
    feeds(&Feeding { chain, place: pass.first, encoder }, parts);
}

pub(crate) fn feed_due(pass: &Pass, chain: &Arc<Chain<Work>>, due: &Due<'_>) {
    let wanting: Vec<&Part> = due.snapshot.parts().iter().filter(|part| owed(pass, part) > 0).collect();
    let held = |part: &Part| feeding(pass, part.opened.id);
    let flown =
        wanting.iter().filter(|part| held(part)).fold(0_u64, |rows, part| rows.saturating_add(owed(pass, part)));
    let mut flying = flown;
    let mut free: Vec<&Part> = wanting.into_iter().filter(|part| !held(part) && !(due.taken)(part.opened.id)).collect();
    free.sort_by_key(|part| Reverse(part.opened.rows.count()));
    let mut chosen = Vec::new();
    for part in free {
        if flying >= due.reach {
            break;
        }
        flying = flying.saturating_add(owed(pass, part));
        chosen.push(part);
    }
    prepare(&pass.done, &chosen);
    feeds(&Feeding { chain, place: pass.first, encoder: due.encoder }, chosen);
}

pub(crate) fn owing(pass: &Pass, snapshot: &Snapshot) -> bool {
    !pass.stopped() && snapshot.parts().iter().any(|part| owed(pass, part) > 0)
}

fn owed(pass: &Pass, part: &Part) -> u64 {
    let covered = covered(&part.vectors);
    let reached = locked(&pass.numberless).reached(part.opened.id, covered).unwrap_or(covered);
    u64::from(part.opened.rows.count().saturating_sub(reached))
}

fn prepare(done: &Mutex<Encoded>, parts: &[&Part]) {
    let mut done = locked(done);
    for part in parts {
        done.entry(part.opened.id).or_default();
    }
}

struct Feeding<'a> {
    chain: &'a Arc<Chain<Work>>,
    place: usize,
    encoder: &'a Arc<dyn Encoder>,
}

fn feeds(feeding: &Feeding<'_>, parts: Vec<&Part>) {
    for part in parts {
        let rows = part.opened.rows.count();
        for first in (covered(&part.vectors)..rows).step_by(at(UNIT_ROWS)) {
            let segment = Arc::clone(&part.opened);
            let count = UNIT_ROWS.min(rows.saturating_sub(first));
            let encoder = Arc::clone(feeding.encoder);
            let chunk = Chunk { segment, first, count, rows: Vec::new(), texts: Vec::new(), ids: Vec::new(), encoder };
            feeding.chain.feed(feeding.place, Work::Chunk(chunk), 1);
        }
    }
}
