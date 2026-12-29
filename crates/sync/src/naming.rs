use std::collections::{BTreeMap, BTreeSet};

use sift_core::hash::ContentHash;
use sift_store::manifest::Attached;

use crate::report::Skipped;

pub const MOST_NAMED_FILES: usize = 100;
pub const NO_VECTOR: &str = "the model gave no vector for a passage: words still find it, meaning does not";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PassageStart {
    pub(crate) document: ContentHash,
    pub(crate) line: u32,
    pub(crate) from: u32,
}

pub(crate) struct Vectorless {
    pub(crate) segment: u64,
    pub(crate) row: u32,
    pub(crate) start: PassageStart,
    pub(crate) holder: String,
}

#[derive(Default)]
pub(crate) struct VectorlessNotes {
    noted: BTreeMap<u64, BTreeMap<u32, Vectorless>>,
    told: VectorlessFound,
}

impl VectorlessNotes {
    pub(crate) fn note(&mut self, passage: Vectorless) {
        self.noted.entry(passage.segment).or_default().insert(passage.row, passage);
    }

    pub(crate) fn publish(&mut self, segment: u64, piece: &Attached) {
        let Some(noted) = self.noted.get_mut(&segment) else { return };
        let held = noted.extract_if(piece.first..piece.first.saturating_add(piece.rows), |_, _| true);
        self.told.extend(held.map(|(_, passage)| passage));
    }

    pub(crate) fn told(&mut self) -> VectorlessFound {
        std::mem::take(&mut self.told)
    }
}

#[derive(Clone, Default)]
pub(crate) struct VectorlessFound {
    passages: BTreeSet<PassageStart>,
    files: BTreeSet<Skipped>,
}

impl VectorlessFound {
    fn extend(&mut self, passages: impl Iterator<Item = Vectorless>) {
        for Vectorless { start, holder, .. } in passages {
            self.passages.insert(start);
            self.name(Skipped { path: holder, reason: NO_VECTOR.to_owned() });
        }
    }

    fn name(&mut self, file: Skipped) {
        if self.files.len() < MOST_NAMED_FILES {
            self.files.insert(file);
        }
    }

    pub(crate) fn gather(&mut self, later: Self) {
        self.passages.extend(later.passages);
        later.files.into_iter().for_each(|file| self.name(file));
    }

    pub(crate) fn count(&self) -> u64 {
        u64::try_from(self.passages.len()).unwrap_or(u64::MAX)
    }

    pub(crate) fn files(&self) -> Vec<Skipped> {
        self.files.iter().cloned().collect()
    }
}
