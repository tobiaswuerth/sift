use std::cmp::Reverse;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::at;
use sift_encode::Encoder;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_sched::chain::Chain;

use crate::asked_again::Asks;
use crate::pass::{Encoded, Pass, feeding};
use crate::plan::WORD_COUNT;
use crate::work::{Chunk, Work};

const UNIT_ROWS: u32 = 256;
pub(crate) const AHEAD: u64 = 16;

pub(crate) struct Due<'a> {
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) encoder: &'a Arc<dyn Encoder>,
    pub(crate) taken: &'a dyn Fn(u64) -> bool,
    pub(crate) reach: u64,
    pub(crate) left_out: Asks,
}

pub(crate) fn feed_due(pass: &Pass, chain: &Arc<Chain<Work>>, due: &Due<'_>) {
    let wanting: Vec<&Part> = due.snapshot.parts().iter().filter(|part| owed(pass, part) > 0).collect();
    if due.left_out == Asks::Again && wanting.is_empty() {
        ask_again(pass, chain, due);
    }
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
    feeds(chain, due.encoder, chosen);
}

fn ask_again(pass: &Pass, chain: &Arc<Chain<Work>>, due: &Due<'_>) {
    let mut asked = locked(&pass.asked);
    let free = due.snapshot.parts().iter().filter(|part| !(due.taken)(part.opened.id));
    let begun: Vec<(&Part, Vec<u32>)> = free.map(|part| (part, asked.begin(part.opened.id))).collect();
    drop(asked);
    for (part, rows) in begun {
        for first in rows {
            let alone = FedRows { first, count: 1, asks: Asks::Again };
            chain.feed(WORD_COUNT, Work::Chunk(chunk(part, due.encoder, &alone)), 1);
        }
    }
}

pub(crate) fn owing(pass: &Pass, snapshot: &Snapshot) -> bool {
    let asked = || locked(&pass.asked).pending();
    !pass.stopped() && (asked() || snapshot.parts().iter().any(|part| owed(pass, part) > 0))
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

fn feeds(chain: &Arc<Chain<Work>>, lent: &Arc<dyn Encoder>, parts: Vec<&Part>) {
    for part in parts {
        let rows = part.opened.rows.count();
        for first in (covered(&part.vectors)..rows).step_by(at(UNIT_ROWS)) {
            let unit = FedRows { first, count: UNIT_ROWS.min(rows.saturating_sub(first)), asks: Asks::First };
            chain.feed(WORD_COUNT, Work::Chunk(chunk(part, lent, &unit)), 1);
        }
    }
}

struct FedRows {
    first: u32,
    count: u32,
    asks: Asks,
}

fn chunk(part: &Part, lent: &Arc<dyn Encoder>, rows: &FedRows) -> Chunk {
    let FedRows { first, count, asks } = *rows;
    let (segment, encoder) = (Arc::clone(&part.opened), Arc::clone(lent));
    Chunk { segment, first, count, rows: Vec::new(), texts: Vec::new(), ids: Vec::new(), encoder, asks }
}
