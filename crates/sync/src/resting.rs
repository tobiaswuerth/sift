use std::collections::{BTreeSet, HashMap};

use sift_core::hash::ContentHash;
use sift_core::rows::{RowSet, overlapping};
use sift_index::snapshot::Part;

#[derive(Default)]
pub(crate) struct Resting {
    rows: HashMap<u64, RowSet>,
    bare: BTreeSet<ContentHash>,
}

impl Resting {
    pub(crate) fn rest(&mut self, part: &Part, row: u32) {
        let empty = || RowSet::empty(part.opened.rows.count());
        self.rows.entry(part.opened.id).or_insert_with(empty).insert(row);
    }

    pub(crate) fn rest_on(&mut self, bare: ContentHash) {
        self.bare.insert(bare);
    }

    pub(crate) const fn bare(&self) -> &BTreeSet<ContentHash> {
        &self.bare
    }

    pub(crate) fn on_dead(&self, part: &Part) -> bool {
        self.rows.get(&part.opened.id).is_some_and(|rows| overlapping(rows, &part.dead))
    }

    pub(crate) fn follow(&mut self, from: u64, moved: &dyn Fn(u32) -> Option<u32>, to: u64, rows: u32) {
        let Some(left) = self.rows.remove(&from) else { return };
        let carried = self.rows.entry(to).or_insert_with(|| RowSet::empty(rows));
        (0..left.rows()).filter(|row| left.contains(*row)).filter_map(moved).for_each(|row| carried.insert(row));
    }
}
