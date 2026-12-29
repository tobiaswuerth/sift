use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_core::held::locked;
use sift_core::num::thin;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::vectors::{Extent, Vectors, coded};
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, Manifest, Segment, vector_name};

use crate::numberless::{PieceRange, end};
use crate::pass::{Pass, kept_width};

type Unplaced = BTreeMap<u32, Vec<u8>>;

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
        let ready: Vec<Vec<u8>> = (first..first.saturating_add(rows)).filter_map(|row| waiting.remove(&row)).collect();
        let id = self.pass.collection.fresh();
        let file = coded(Extent { first, rows, width: self.width }, &ready.concat());
        let imprint = self.pass.collection.files().place(&vector_name(segment, id), &file)?;
        Ok(Some(Attached { id, first, rows, imprint }))
    }

    fn attached(&self, part: &Part, segment: &mut Segment, waiting: &mut Unplaced) -> Result<Attaching, Failure> {
        let rows = segment.rows;
        let from = locked(&self.pass.numberless).first(segment.id).unwrap_or(rows);
        let mut reached = covered(&part.vectors);
        let named = self.placed(segment.id, &PieceRange { first: reached, end: from, least: 1 }, waiting)?;
        reached = named.as_ref().map_or(reached, end);
        segment.parts.extend(named);
        if reached == from && from < rows && !self.pass.stopped() {
            reached = self.withheld(segment, from, waiting)?;
        }
        Ok(Attaching { named, complete: reached == rows })
    }

    fn withheld(&self, segment: &Segment, from: u32, waiting: &mut Unplaced) -> Result<u32, Failure> {
        let range = locked(&self.pass.numberless).wanted(segment, from);
        let Some(piece) = self.placed(segment.id, &range, waiting)? else { return Ok(range.first) };
        locked(&self.pass.numberless).withhold(segment.id, piece);
        Ok(end(&piece))
    }
}

struct AttachedPiece {
    segment: u64,
    piece: Attached,
}

struct Attaching {
    named: Option<Attached>,
    complete: bool,
}

pub(crate) fn attach(pass: &Pass) -> Result<Vec<u64>, Failure> {
    let Some(encoder) = pass.encoder() else { return Ok(Vec::new()) };
    let turn = pass.collection.turn();
    let before = turn.snapshot();
    forget_adrift(pass, &before)?;
    let mut manifest = before.manifest().clone();
    let given = !pass.stopped() && give_back(pass, &before, &mut manifest);
    let mut done = locked(&pass.done);
    let placing = Placing { pass, width: kept_width(pass.dimensions, encoder.as_ref()) };
    let (mut pieces, mut complete) = (Vec::new(), Vec::new());
    for (part, segment) in before.parts().iter().zip(&mut manifest.segments) {
        let Some(waiting) = done.get_mut(&segment.id) else { continue };
        let attached = placing.attached(part, segment, waiting)?;
        pieces.extend(attached.named.map(|piece| AttachedPiece { segment: segment.id, piece }));
        if attached.complete {
            complete.push(segment.id);
        }
    }
    drop(done);
    if given || !pieces.is_empty() {
        manifest.encoder = Some(encoder.told().package);
        turn.publish(manifest)?;
        count_vectors(pass, &pieces);
        pass.collection.files().sweep()?;
    }
    locked(&pass.asked).place(&complete);
    Ok(complete)
}

fn give_back(pass: &Pass, before: &Snapshot, manifest: &mut Manifest) -> bool {
    let fed: BTreeSet<u64> = locked(&pass.done).keys().copied().collect();
    let mut asked = locked(&pass.asked);
    asked.keep(&before.parts().iter().map(|part| part.opened.id).collect());
    let mut given = false;
    for (part, segment) in before.parts().iter().zip(&mut manifest.segments) {
        let Some(first) = asked.first_answer(segment.id).filter(|_| !fed.contains(&segment.id)) else { continue };
        let ends_before = |file: &&Arc<Vectors>| file.first().saturating_add(file.rows()) <= first;
        let whole = part.vectors.iter().take_while(ends_before).count();
        given |= whole < segment.parts.len();
        segment.parts.truncate(whole);
    }
    given
}

pub(crate) fn name_withheld(pass: &Pass) -> Result<(), Failure> {
    let Some(encoder) = pass.encoder().filter(|_| !pass.stopped()) else { return Ok(()) };
    let turn = pass.collection.turn();
    let before = turn.snapshot();
    forget_adrift(pass, &before)?;
    let mut manifest = before.manifest().clone();
    let mut named = Vec::new();
    let mut numberless = locked(&pass.numberless);
    for segment in &mut manifest.segments {
        let pieces = numberless.released(segment.id);
        named.extend(pieces.iter().map(|piece| AttachedPiece { segment: segment.id, piece: *piece }));
        segment.parts.extend(pieces);
    }
    drop(numberless);
    if !named.is_empty() {
        manifest.encoder = Some(encoder.told().package);
        turn.publish(manifest)?;
        count_vectors(pass, &named);
    }
    Ok(())
}

fn count_vectors(pass: &Pass, pieces: &[AttachedPiece]) {
    let mut naming = locked(&pass.naming);
    for AttachedPiece { segment, piece } in pieces {
        naming.publish(*segment, piece);
        pass.encoded.fetch_add(u64::from(piece.rows), Ordering::SeqCst);
    }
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
