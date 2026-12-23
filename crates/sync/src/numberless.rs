use std::collections::{BTreeMap, BTreeSet};

use sift_core::num::wide;
use sift_store::manifest::{Attached, Segment, vector_name};

use crate::report::Skipped;

pub const MOST_NUMBERLESS: usize = 100;
pub const PIECES_A_SEGMENT: u32 = 256;
const REASON: &str = "the model gave no vector for a passage: words still find it, meaning does not";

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
    first: BTreeMap<u64, u32>,
    withheld: BTreeMap<u64, Vec<Attached>>,
}

impl Numberless {
    pub(crate) fn admitted(&mut self, passage: Vectorless) -> bool {
        let admitted = self.count < wide(MOST_NUMBERLESS);
        if admitted {
            let Vectorless { segment, row, holder } = passage;
            self.count = self.count.saturating_add(1);
            self.files.extend(holder.map(|path| Skipped { path, reason: REASON.to_owned() }));
            self.first.entry(segment).and_modify(|first| *first = row.min(*first)).or_insert(row);
        }
        admitted
    }

    pub(crate) fn first(&self, segment: u64) -> Option<u32> {
        self.first.get(&segment).copied()
    }

    pub(crate) fn reached(&self, segment: u64) -> Option<u32> {
        self.withheld.get(&segment)?.last().map(end)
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

    pub(crate) fn forgotten(&mut self) -> Vec<String> {
        let forgotten = std::mem::take(&mut self.withheld);
        let named = |(segment, pieces): (u64, Vec<Attached>)| {
            pieces.into_iter().map(move |piece| vector_name(segment, piece.id))
        };
        forgotten.into_iter().flat_map(named).collect()
    }
}

pub(crate) struct Vectorless {
    pub(crate) segment: u64,
    pub(crate) row: u32,
    pub(crate) holder: Option<String>,
}
