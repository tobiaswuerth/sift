use sift_core::held::locked;
use sift_core::num::at;
use sift_encode::Encoder;
use sift_sched::chain::Unit;
use sift_store::failure::Failure;

use crate::control::Judged;
use crate::numberless::Vectorless;
use crate::pass::{Pass, Stopped, Stored, directed, stored};
use crate::work::{Chunk, Work};

pub(crate) struct JudgedRows<'a> {
    pub(crate) units: &'a [Unit<Work>],
    pub(crate) places: &'a [usize],
    pub(crate) judged: Vec<Judged>,
}

pub(crate) fn deposit(run: &Pass, encoder: &dyn Encoder, looked: JudgedRows<'_>) -> Vec<usize> {
    let width = at(run.width(encoder));
    let mut without = Vec::new();
    for (place, vector) in looked.places.iter().zip(looked.judged) {
        let Some(Work::Chunk(chunk)) = looked.units.get(*place).map(|unit| &unit.item) else { continue };
        match vector.and_then(|vector| directed(&vector, width)) {
            Some(kept) => keep(run, chunk, kept),
            None => without.push(*place),
        }
    }
    without
}

fn keep(run: &Pass, chunk: &Chunk, kept: Stored) {
    locked(&run.done).entry(chunk.segment.id).or_default().insert(chunk.first, kept);
}

pub(crate) fn leave_out(run: &Pass, encoder: &dyn Encoder, chunk: &Chunk) -> Result<(), Stopped> {
    let holder = holder(run, chunk).map_err(Stopped::Store)?;
    let passage = Vectorless { segment: chunk.segment.id, row: chunk.first, holder };
    if !locked(&run.numberless).admitted(passage) {
        return Err(Stopped::Numberless);
    }
    keep(run, chunk, stored(&vec![0.0; at(run.width(encoder))]));
    Ok(())
}

fn holder(run: &Pass, chunk: &Chunk) -> Result<Option<String>, Failure> {
    let io = run.collection.bulk();
    let Some(span) = chunk.segment.rows.span(io, chunk.first)? else { return Ok(None) };
    let Some(content) = chunk.segment.texts.content(io, span.content)? else { return Ok(None) };
    Ok(run.collection.snapshot().catalog().holders(io, &content.hash, 1)?.pop())
}
