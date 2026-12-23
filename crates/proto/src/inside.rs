use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::read_listed;
use crate::readout::short;

const MOST_STEPS: u64 = 8;
const MOST_FAMILIES: u64 = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct InnerPlace {
    steps: Vec<u32>,
}

impl InnerPlace {
    #[must_use]
    pub fn inner(&self, step: u32) -> Self {
        Self { steps: self.steps.iter().copied().chain(std::iter::once(step)).collect() }
    }

    #[must_use]
    pub const fn depth(&self) -> usize {
        self.steps.len()
    }

    #[must_use]
    pub fn encloses(&self, other: &Self) -> bool {
        self.depth() < other.depth() && other.steps.starts_with(&self.steps)
    }

    #[must_use]
    pub fn done_by(&self, after: &Self) -> bool {
        self <= after && !self.encloses(after)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadTerms {
    pub after: InnerPlace,
    pub unread: Vec<String>,
}

pub(crate) fn write_place(writer: &mut Writer, place: &InnerPlace) {
    writer.number(wide(place.steps.len()));
    for step in &place.steps {
        writer.number(u64::from(*step));
    }
}

pub(crate) fn read_place(reader: &mut Reader<'_>) -> Result<InnerPlace, Damaged> {
    Ok(InnerPlace { steps: read_listed(reader, MOST_STEPS, Reader::small)? })
}

pub(crate) fn write_terms(writer: &mut Writer, terms: &ReadTerms) {
    write_place(writer, &terms.after);
    writer.number(wide(terms.unread.len()));
    for family in &terms.unread {
        writer.text(family);
    }
}

pub(crate) fn read_terms(reader: &mut Reader<'_>) -> Result<ReadTerms, Damaged> {
    Ok(ReadTerms { after: read_place(reader)?, unread: read_listed(reader, MOST_FAMILIES, short)? })
}
