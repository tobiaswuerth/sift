use std::collections::{BTreeMap, BTreeSet};

use sift_store::manifest::{Attached, Segment, vector_name};

use crate::report::Skipped;

pub const MOST_NUMBERLESS: usize = 100;
pub const PIECES_A_SEGMENT: u32 = 256;
pub const NO_VECTOR: &str = "the model gave no vector for a passage: words still find it, meaning does not";

pub struct PieceRange {
    pub first: u32,
    pub end: u32,
    pub least: u32,
}

impl PieceRange {
    #[must_use]
    pub const fn worth(&self, ready: u32) -> bool {
        ready > 0 && (ready >= self.least || self.first.saturating_add(ready) == self.end)
    }
}

pub(crate) const fn end(piece: &Attached) -> u32 {
    piece.first.saturating_add(piece.rows)
}

#[derive(Clone, Default)]
pub struct Numberless {
    pub(crate) count: u64,
    pub(crate) files: BTreeSet<Skipped>,
    rows: BTreeMap<u64, BTreeSet<u32>>,
    withheld: BTreeMap<u64, Vec<Attached>>,
}

impl Numberless {
    pub(crate) fn admitted(&mut self, passage: Vectorless) -> bool {
        let Vectorless { segment, row, holder } = passage;
        if self.rows.get(&segment).is_some_and(|rows| rows.contains(&row)) {
            return true;
        }
        if self.rows.values().map(BTreeSet::len).sum::<usize>() >= MOST_NUMBERLESS {
            return false;
        }
        self.name(holder);
        self.rows.entry(segment).or_default().insert(row)
    }

    pub(crate) fn name(&mut self, holder: String) {
        self.count = self.count.saturating_add(1);
        if self.files.len() < MOST_NUMBERLESS {
            self.files.insert(Skipped { path: holder, reason: NO_VECTOR.to_owned() });
        }
    }

    pub(crate) fn first(&self, segment: u64) -> Option<u32> {
        self.rows.get(&segment)?.first().copied()
    }

    pub(crate) fn reached(&self, segment: u64, covered: u32) -> Option<u32> {
        let pieces = self.withheld.get(&segment)?;
        pieces.first().filter(|piece| piece.first == covered)?;
        pieces.last().map(end)
    }

    #[must_use]
    pub fn wanted(&self, segment: &Segment, from: u32) -> PieceRange {
        PieceRange {
            first: self.withheld.get(&segment.id).and_then(|pieces| pieces.last()).map_or(from, end),
            end: segment.rows,
            least: segment.rows.div_ceil(PIECES_A_SEGMENT),
        }
    }

    pub fn withhold(&mut self, segment: u64, piece: Attached) {
        self.withheld.entry(segment).or_default().push(piece);
    }

    pub(crate) fn segments(&self) -> impl Iterator<Item = u64> {
        self.withheld.keys().copied()
    }

    pub fn released(&mut self, segment: u64) -> Vec<Attached> {
        self.withheld.remove(&segment).unwrap_or_default()
    }

    pub(crate) fn adrift(&mut self, segment: u64, covered: u32) -> Vec<String> {
        if self.withheld.contains_key(&segment) && self.reached(segment, covered).is_none() {
            files(segment, self.released(segment))
        } else {
            Vec::new()
        }
    }

    pub(crate) fn forgotten(&mut self) -> Vec<String> {
        let forgotten = std::mem::take(&mut self.withheld);
        forgotten.into_iter().flat_map(|(segment, pieces)| files(segment, pieces)).collect()
    }
}

fn files(segment: u64, pieces: Vec<Attached>) -> Vec<String> {
    pieces.into_iter().map(|piece| vector_name(segment, piece.id)).collect()
}

pub(crate) struct Vectorless {
    pub(crate) segment: u64,
    pub(crate) row: u32,
    pub(crate) holder: String,
}
