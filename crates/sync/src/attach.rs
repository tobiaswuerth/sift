use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use sift_core::held::locked;
use sift_core::num::thin;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::vectors::{Extent, coded};
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, Segment, vector_name};

use crate::numberless::{PieceRange, end};
use crate::pass::{Pass, Stored};

type Unplaced = BTreeMap<u32, Stored>;

struct Placing<'a> {
    pass: &'a Pass,
    width: u32,
}

impl Placing<'_> {
    fn placed(&self, segment: u64, range: &PieceRange, waiting: &mut Unplaced) -> Result<Option<Attached>, Failure> {
        let first = range.first;
        let rows = thin((first..range.end).take_while(|row| waiting.contains_key(row)).count());
        if !range.worth(rows) {
            return Ok(None);
        }
        let ready: Vec<Stored> = (first..first.saturating_add(rows)).filter_map(|row| waiting.remove(&row)).collect();
        let id = self.pass.collection.fresh();
        let signs: Vec<u8> = ready.iter().flat_map(|stored| stored.signs.iter().copied()).collect();
        let codes: Vec<u8> = ready.iter().flat_map(|stored| stored.codes.iter().copied()).collect();
        let file = coded(Extent { first, rows, width: self.width }, &signs, &codes);
        let imprint = self.pass.collection.files().place(&vector_name(segment, id), &file)?;
        Ok(Some(Attached { id, first, rows, imprint }))
    }

    fn attached(&self, part: &Part, segment: &mut Segment, waiting: &mut Unplaced) -> Result<Attaching, Failure> {
        let rows = segment.rows;
        let from = locked(&self.pass.numberless).first(segment.id).unwrap_or(rows);
        let mut reached = covered(&part.vectors);
        let named = self.placed(segment.id, &PieceRange { first: reached, end: from, least: 1 }, waiting)?;
        let added = named.map_or(0, |named| named.rows);
        reached = named.as_ref().map_or(reached, end);
        segment.parts.extend(named);
        if reached == from && from < rows && !self.pass.stopped() {
            reached = self.withheld(segment, from, waiting)?;
        }
        Ok(Attaching { added, complete: reached == rows })
    }

    fn withheld(&self, segment: &Segment, from: u32, waiting: &mut Unplaced) -> Result<u32, Failure> {
        let range = locked(&self.pass.numberless).wanted(segment, from);
        let Some(piece) = self.placed(segment.id, &range, waiting)? else { return Ok(range.first) };
        locked(&self.pass.numberless).withhold(segment.id, piece);
        Ok(end(&piece))
    }
}

struct Attaching {
    added: u32,
    complete: bool,
}

pub(crate) fn attach(pass: &Pass) -> Result<Vec<u64>, Failure> {
    let Some(encoder) = pass.loan.encoder() else { return Ok(Vec::new()) };
    let turn = pass.collection.turn();
    let before = turn.snapshot();
    forget_adrift(pass, &before)?;
    let mut manifest = before.manifest().clone();
    let mut done = locked(&pass.done);
    let placing = Placing { pass, width: pass.width(encoder.as_ref()) };
    let (mut added, mut complete) = (0_u64, Vec::new());
    for (part, segment) in before.parts().iter().zip(&mut manifest.segments) {
        let Some(waiting) = done.get_mut(&segment.id) else { continue };
        let attached = placing.attached(part, segment, waiting)?;
        added = added.saturating_add(u64::from(attached.added));
        if attached.complete {
            complete.push(segment.id);
        }
    }
    drop(done);
    if added > 0 {
        manifest.encoder = Some(encoder.model().weights);
        turn.publish(manifest)?;
        pass.encoded.fetch_add(added, Ordering::SeqCst);
        pass.collection.files().sweep()?;
    }
    Ok(complete)
}

pub(crate) fn name_withheld(pass: &Pass) -> Result<(), Failure> {
    let Some(encoder) = pass.loan.encoder().filter(|_| !pass.stopped()) else { return Ok(()) };
    let turn = pass.collection.turn();
    let before = turn.snapshot();
    forget_adrift(pass, &before)?;
    let mut manifest = before.manifest().clone();
    let mut added = 0_u64;
    let mut numberless = locked(&pass.numberless);
    for segment in &mut manifest.segments {
        let pieces = numberless.released(segment.id);
        added = pieces.iter().fold(added, |sum, piece| sum.saturating_add(u64::from(piece.rows)));
        segment.parts.extend(pieces);
    }
    drop(numberless);
    if added > 0 {
        manifest.encoder = Some(encoder.model().weights);
        turn.publish(manifest)?;
        pass.encoded.fetch_add(added, Ordering::SeqCst);
    }
    Ok(())
}

fn forget_adrift(pass: &Pass, snapshot: &Snapshot) -> Result<(), Failure> {
    let mut numberless = locked(&pass.numberless);
    let parts = snapshot.parts().iter();
    let adrift: Vec<String> =
        parts.flat_map(|part| numberless.adrift(part.opened.id, covered(&part.vectors))).collect();
    drop(numberless);
    pass.collection.files().discard(&adrift)
}

pub(crate) fn forget_withheld(pass: &Pass) -> Result<(), Failure> {
    let forgotten = locked(&pass.numberless).forgotten();
    pass.collection.files().discard(&forgotten)
}
