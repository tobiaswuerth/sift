use std::collections::{BTreeMap, BTreeSet};

use sift_index::scan::covered;
use sift_index::snapshot::{Snapshot, vectorless};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asks {
    First,
    Again,
}

#[derive(Default)]
pub(crate) struct LeftOutAsked {
    unfed: BTreeMap<u64, Vec<u32>>,
    waiting: BTreeMap<u64, BTreeSet<u32>>,
    answered: BTreeMap<u64, BTreeMap<u32, Vec<u8>>>,
}

impl LeftOutAsked {
    pub(crate) fn of(before: &Snapshot) -> Self {
        let whole = before.parts().iter().filter(|part| covered(&part.vectors) == part.opened.rows.count());
        let left_out = whole.map(|part| (part.opened.id, vectorless(part).collect::<Vec<u32>>()));
        Self { unfed: left_out.filter(|(_, rows)| !rows.is_empty()).collect(), ..Self::default() }
    }

    pub(crate) fn begin(&mut self, segment: u64) -> Vec<u32> {
        let rows = self.unfed.remove(&segment).unwrap_or_default();
        if !rows.is_empty() {
            self.waiting.entry(segment).or_default().extend(rows.iter().copied());
        }
        rows
    }

    pub(crate) fn answer(&mut self, segment: u64, row: u32, codes: Vec<u8>) {
        self.fail(segment, row);
        self.answered.entry(segment).or_default().insert(row, codes);
    }

    pub(crate) fn fail(&mut self, segment: u64, row: u32) {
        let emptied = self.waiting.get_mut(&segment).is_some_and(|rows| {
            rows.remove(&row);
            rows.is_empty()
        });
        if emptied {
            self.waiting.remove(&segment);
        }
    }

    pub(crate) fn keep(&mut self, held: &BTreeSet<u64>) {
        self.unfed.retain(|segment, _| held.contains(segment));
        self.waiting.retain(|segment, _| held.contains(segment));
        self.answered.retain(|segment, _| held.contains(segment));
    }

    pub(crate) fn holds(&self, segment: u64) -> bool {
        asks(self, segment) || self.answered.contains_key(&segment)
    }

    pub(crate) fn pending(&self) -> bool {
        !(self.unfed.is_empty() && self.waiting.is_empty() && self.answered.is_empty())
    }

    pub(crate) fn first_answer(&self, segment: u64) -> Option<u32> {
        let rows = self.answered.get(&segment).filter(|_| !asks(self, segment))?;
        rows.keys().next().copied()
    }

    pub(crate) fn answers(&self, segment: u64) -> BTreeMap<u32, Vec<u8>> {
        self.answered.get(&segment).cloned().unwrap_or_default()
    }

    pub(crate) fn place(&mut self, segments: &[u64]) {
        self.answered.retain(|segment, _| !segments.contains(segment));
    }
}

fn asks(asked: &LeftOutAsked, segment: u64) -> bool {
    asked.unfed.contains_key(&segment) || asked.waiting.contains_key(&segment)
}
