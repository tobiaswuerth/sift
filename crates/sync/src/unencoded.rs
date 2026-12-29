use std::sync::Arc;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_encode::TextRole;
use sift_index::blanks::blank;
use sift_index::snapshot::Snapshot;
use sift_index::vectors::Vectors;
use sift_sched::chain::Emit;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::asked_again::Asks;
use crate::deposit::take_over;
use crate::pass::{Pass, Stopped, donors};
use crate::work::{Chunk, Work};

pub(crate) fn read(run: &Pass, mut work: Chunk, emit: &mut Emit<Work>) {
    match unencoded(run, &work) {
        Ok(Unencoded { rows, texts }) => (work.rows, work.texts) = (rows, texts),
        Err(failure) => return run.fail(Stopped::Store(failure)),
    }
    let weight = wide(work.texts.iter().map(String::len).sum());
    emit.on(Work::Chunk(work), weight);
}

struct Unencoded {
    rows: Vec<u32>,
    texts: Vec<String>,
}

fn unencoded(run: &Pass, work: &Chunk) -> Result<Unencoded, Failure> {
    let (io, donors) = (run.collection.bulk(), donors(run));
    let (mut rows, mut places) = (Vec::new(), Vec::new());
    let mut answers = locked(&run.asked).answers(work.segment.id);
    let end = work.first.saturating_add(work.count);
    for (row, keyed) in (work.first..).zip(work.segment.rows.keyed(io, work.first..end)?) {
        let held = match (work.asks, answers.remove(&row)) {
            (Asks::Again, _) => None,
            (Asks::First, Some(answer)) => Some(answer),
            (Asks::First, None) => kept(&Donated { donors: &donors, io }, &keyed.key)?,
        };
        if let Some(codes) = held {
            if blank(&codes) {
                take_over(run, &work.segment, row)?;
            }
            locked(&run.done).entry(work.segment.id).or_default().insert(row, codes);
        } else {
            rows.push(row);
            places.push(keyed.span);
        }
    }
    Ok(Unencoded { rows, texts: work.segment.passages(io, &places)? })
}

struct Donated<'a> {
    donors: &'a Snapshot,
    io: Io<'a>,
}

fn kept(donated: &Donated<'_>, key: &[u8; 16]) -> Result<Option<Vec<u8>>, Failure> {
    let io = donated.io;
    for part in donated.donors.parts().iter().filter(|part| !part.vectors.is_empty()) {
        let Some(row) = part.opened.rows.keys().find(io, key)? else { continue };
        let holding =
            |vectors: &&Arc<Vectors>| row.checked_sub(vectors.first()).is_some_and(|local| local < vectors.rows());
        if let Some(vectors) = part.vectors.iter().find(holding) {
            let local = row.saturating_sub(vectors.first());
            let one = local..local.saturating_add(1);
            return vectors.codes(io, one).map(Some);
        }
    }
    Ok(None)
}

pub(crate) fn cut(run: &Pass, work: &Chunk, emit: &mut Emit<Work>) {
    let mut cut = Vec::with_capacity(work.texts.len());
    for (row, text) in work.rows.iter().zip(&work.texts) {
        match work.encoder.tokens(text, TextRole::Passage) {
            Ok(ids) => cut.push((*row, ids)),
            Err(fault) => return run.fail(Stopped::Model(fault)),
        }
    }
    cut.sort_by_key(|(_, ids)| ids.len());
    for (first, ids) in cut {
        let weight = wide(ids.len());
        run.tally.queue(weight, run.collection.clock().now());
        let (segment, encoder) = (Arc::clone(&work.segment), Arc::clone(&work.encoder));
        let chunk =
            Chunk { segment, first, count: 1, rows: Vec::new(), texts: Vec::new(), ids, encoder, asks: work.asks };
        emit.on(Work::Chunk(chunk), weight);
    }
}
