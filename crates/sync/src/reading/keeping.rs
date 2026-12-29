use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::page::PageEnd;
use sift_core::time::Moment;
use sift_index::collection::Collection;
use sift_proto::reading::PageText;
use sift_store::failure::Failure;
use sift_store::pages::{PictureText, pictured};
use sift_store::records::{PageKey, PageOutcome, PageRecord, ReadBy};

use super::bench::PageAt;
use crate::paging::{PageKept, ReadPages};
use crate::publish::publish_pages;
use crate::report::PagesReport;

const PUBLISHED_EVERY: Duration = Duration::from_secs(30);
const MOST_UNPUBLISHED: u64 = 1 << 20;
const PAGE_WEIGHT: u64 = 1 << 8;

pub(super) struct Keeping<'a> {
    collection: &'a Collection,
    by: ReadBy,
    drawing: u64,
    told: &'a Mutex<PagesReport>,
    read: ReadPages,
    shown: HashMap<ContentHash, PageKey>,
    weight: u64,
    published: Moment,
}

pub(super) fn packed(seen: &PageText) -> Result<PictureText, Failure> {
    Ok(PictureText { end: seen.end, packed: crate::placing::packed(&seen.text)? })
}

pub(super) fn count_loss(keeping: &Keeping<'_>) {
    let mut told = locked(keeping.told);
    told.restarts = told.restarts.saturating_add(1);
}

pub(super) fn losses_counted(keeping: &Keeping<'_>) -> u64 {
    locked(keeping.told).restarts
}

impl<'a> Keeping<'a> {
    pub(super) fn new(collection: &'a Collection, by: ReadBy, drawing: u64, told: &'a Mutex<PagesReport>) -> Self {
        let published = collection.clock().now();
        Self { collection, by, drawing, told, read: ReadPages::new(), shown: HashMap::new(), weight: 0, published }
    }

    pub(super) const fn by(&self) -> ReadBy {
        self.by
    }

    pub(super) fn now(&self) -> Moment {
        self.collection.clock().now()
    }

    pub(super) fn count(&self) -> u64 {
        let told = locked(self.told);
        let published = told.read.saturating_add(told.cut).saturating_add(told.refused);
        published.saturating_add(wide(self.read.len()))
    }

    pub(super) fn known(&self, picture: &ContentHash) -> Result<Option<PictureText>, Failure> {
        let fresh = self.shown.get(picture).and_then(|key| self.read.get(key));
        if let Some(PageKept { record, packed }) = fresh
            && let PageOutcome::Read { end, .. } = record.outcome
        {
            return Ok(Some(PictureText { end, packed: packed.clone() }));
        }
        pictured(self.collection.snapshot().pages(), self.collection.working(), picture)
    }

    pub(super) fn keep(&mut self, pages: &[PageAt], picture: ContentHash, text: &PictureText) {
        for page in pages {
            let key = page.key();
            self.shown.insert(picture, key);
            let (by, outcome) = (page.read_by(self.by), PageOutcome::Read { picture, end: text.end });
            let record = PageRecord { key, drawing: page.drawn_as(self.drawing), by, outcome };
            self.enter(PageKept { record, packed: text.packed.clone() });
        }
    }

    pub(super) fn refuse(&mut self, pages: &[PageAt], model: ContentHash, reason: &str) {
        for page in pages {
            let (by, outcome) =
                (ReadBy { model, ..page.read_by(self.by) }, PageOutcome::Refused { reason: reason.to_owned() });
            let record = PageRecord { key: page.key(), drawing: page.drawn_as(self.drawing), by, outcome };
            self.enter(PageKept { record, packed: Vec::new() });
        }
    }

    fn enter(&mut self, page: PageKept) {
        self.weight = self.weight.saturating_add(PAGE_WEIGHT).saturating_add(wide(page.packed.len()));
        self.read.insert(page.record.key, page);
    }

    pub(super) fn publish_due(&mut self) -> Result<(), Failure> {
        let waited = self.now().since(self.published);
        if waited < PUBLISHED_EVERY && self.weight < MOST_UNPUBLISHED { Ok(()) } else { self.publish() }
    }

    pub(super) fn publish(&mut self) -> Result<(), Failure> {
        self.published = self.now();
        if self.read.is_empty() {
            return Ok(());
        }
        let kept = publish_pages(self.collection, &self.read)?;
        let mut told = locked(self.told);
        let read = std::mem::take(&mut self.read).into_values();
        for page in read.filter(|page| kept.contains(&page.record.key.content)) {
            let count = match page.record.outcome {
                PageOutcome::Read { end: PageEnd::Whole, .. } => &mut told.read,
                PageOutcome::Read { end: PageEnd::AtBound | PageEnd::InLoop, .. } => &mut told.cut,
                PageOutcome::Refused { .. } => &mut told.refused,
            };
            *count = count.saturating_add(1);
        }
        drop(told);
        self.shown.clear();
        self.weight = 0;
        Ok(())
    }
}
