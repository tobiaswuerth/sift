use sift_core::held::locked;
use sift_core::num::at;
use sift_encode::Encoder;
use sift_index::snapshot::Opened;
use sift_sched::chain::Unit;
use sift_store::failure::Failure;

use crate::asked_again::Asks;
use crate::control::Judged;
use crate::naming::{LeftOutFor, PassageStart, Vectorless};
use crate::pass::{Pass, Stopped, directed, kept_width};
use crate::work::{Chunk, Work};

pub(crate) struct JudgedRows<'a> {
    pub(crate) units: &'a [Unit<Work>],
    pub(crate) places: &'a [usize],
    pub(crate) judged: Vec<Judged>,
}

pub(crate) fn deposit(run: &Pass, encoder: &dyn Encoder, looked: JudgedRows<'_>) -> Vec<usize> {
    let width = at(kept_width(run.dimensions, encoder));
    let mut without = Vec::new();
    for (place, vector) in looked.places.iter().zip(looked.judged) {
        let Some(Work::Chunk(chunk)) = looked.units.get(*place).map(|unit| &unit.item) else { continue };
        match vector.and_then(|vector| directed(&vector, width)) {
            Some(codes) => keep(run, chunk, codes),
            None => without.push(*place),
        }
    }
    without
}

fn keep(run: &Pass, chunk: &Chunk, codes: Vec<u8>) {
    match chunk.asks {
        Asks::First => {
            locked(&run.done).entry(chunk.segment.id).or_default().insert(chunk.first, codes);
        }
        Asks::Again => locked(&run.asked).answer(chunk.segment.id, chunk.first, codes),
    }
}

pub(crate) fn leave_out(run: &Pass, encoder: &dyn Encoder, chunk: &Chunk, why: LeftOutFor) -> Result<(), Stopped> {
    let found = vectorless(run, &chunk.segment, chunk.first).map_err(Stopped::Store)?;
    let passage = found.map(|passage| Vectorless { why, ..passage });
    if chunk.asks == Asks::Again {
        locked(&run.asked).fail(chunk.segment.id, chunk.first);
        if let Some(passage) = passage {
            locked(&run.naming).tell(passage);
        }
        return Ok(());
    }
    if let Some(passage) = passage {
        if !locked(&run.numberless).admitted(passage.segment, passage.row) {
            return Err(Stopped::Numberless);
        }
        locked(&run.naming).note(passage);
    }
    keep(run, chunk, vec![0; at(kept_width(run.dimensions, encoder))]);
    Ok(())
}

pub(crate) fn take_over(run: &Pass, segment: &Opened, row: u32) -> Result<(), Failure> {
    if let Some(passage) = vectorless(run, segment, row)? {
        locked(&run.naming).note(passage);
    }
    Ok(())
}

fn vectorless(run: &Pass, segment: &Opened, row: u32) -> Result<Option<Vectorless>, Failure> {
    let io = run.collection.bulk();
    let Some(span) = segment.rows.span(io, row)? else { return Ok(None) };
    let Some(document) = segment.document(io, row)? else { return Ok(None) };
    let start = PassageStart { document, line: span.first_line, from: span.from };
    let holder = run.collection.snapshot().catalog().holders(io, &document, 1)?.pop();
    Ok(holder.map(|holder| Vectorless { segment: segment.id, row, start, holder, why: LeftOutFor::NoVector }))
}
