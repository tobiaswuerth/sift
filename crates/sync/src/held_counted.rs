use std::collections::BTreeSet;

use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_store::failure::Failure;
use sift_store::records::ReadBy;

use crate::page_texts::{ReadingsKnown, pages_left};
use crate::report::HeldBack;
use crate::unpublished_readings::UnpublishedReadings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldCounted {
    pub held: HeldBack,
    pub whole: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct HoldsCounting {
    pub by: Option<ReadBy>,
    pub drawing: u64,
    pub until: Option<Deadline>,
}

pub fn held_counted(collection: &Collection, asked: &HoldsCounting) -> Result<HeldCounted, Failure> {
    let HoldsCounting { by, drawing, until } = *asked;
    let (snapshot, io, unpublished) = (collection.snapshot(), collection.working(), UnpublishedReadings::default());
    let total = snapshot.manifest().listed;
    let (mut met, mut read, mut whole) = (BTreeSet::new(), 0_u64, true);
    snapshot.holds().paths(io, &mut |held| {
        whole = until.is_none_or(|until| !until.passed(collection.clock()));
        if !whole || !met.insert(held.content) {
            return Ok(whole);
        }
        let Some(pages) = snapshot.holds().pages(io, &held.content)? else { return Ok(true) };
        let known = ReadingsKnown::of(collection, &unpublished, held.content, drawing)?;
        let listed = wide(pages.listed.len());
        read = read.saturating_add(listed.saturating_sub(pages_left(&known, pages, by)?));
        Ok(true)
    })?;
    let held = HeldBack { documents: total.documents, pages_left: total.pages.saturating_sub(read) };
    Ok(HeldCounted { held, whole })
}
