use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::at;
use sift_encode::Encoder;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_sched::chain::Chain;

use crate::pass::{Encoded, Pass};
use crate::work::{Chunk, Work};

const UNIT_ROWS: u32 = 256;

pub(crate) fn feed(pass: &Pass, chain: &Arc<Chain<Work>>, snapshot: &Snapshot, encoder: &Arc<dyn Encoder>) {
    let parts: Vec<&Part> = snapshot.parts().iter().filter(|part| wanting(part)).collect();
    prepare(&pass.done, &parts);
    feeds(&Feeding { chain, place: pass.first, encoder }, parts);
}

pub(crate) fn feed_new(pass: &Pass, chain: &Arc<Chain<Work>>, snapshot: &Snapshot, ids: &[u64]) {
    let Some(encoder) = pass.loan.encoder().filter(|_| !ids.is_empty()) else { return };
    let parts: Vec<&Part> =
        snapshot.parts().iter().filter(|part| ids.contains(&part.opened.id) && wanting(part)).collect();
    prepare(&pass.done, &parts);
    feeds(&Feeding { chain, place: pass.first, encoder: &encoder }, parts);
}

fn wanting(part: &Part) -> bool {
    covered(&part.vectors) != part.opened.rows.count()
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

fn feeds(feeding: &Feeding<'_>, mut parts: Vec<&Part>) {
    parts.sort_by_key(|part| part.opened.rows.count());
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
