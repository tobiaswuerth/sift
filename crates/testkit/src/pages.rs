use std::collections::BTreeMap;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageEnd};
use sift_core::time::Deadline;
use sift_core::wire::Damaged;
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::layer_writing::LayerWriting;
use sift_store::manifest::{Layered, pages_name};
use sift_store::page_layer::PageLayerWriter;
use sift_store::publish::{drafted, promote};
use sift_store::readings::{PictureAsked, PictureReading, ReadingKey, ReadingOutcome, ReadingStep};
use sift_store::records::{PageDrawing, PageKey, PageOutcome, PageRecord, PagedDocument, ReadBy};
use sift_store::spool::Spool;

use crate::converter::DRAWN_AT_FIRST;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageRows {
    pub documents: BTreeMap<ContentHash, PagedDocument>,
    pub pages: BTreeMap<PageKey, PageRecord>,
    pub readings: BTreeMap<ReadingKey, PictureReading>,
}

impl PageRows {
    pub fn note(&mut self, document: PagedDocument) {
        self.documents.insert(document.content, document);
    }

    pub fn keep(&mut self, record: PageRecord) {
        self.pages.insert(record.key, record);
    }

    pub fn read(&mut self, reading: PictureReading) {
        self.readings.insert(reading.key, reading);
    }
}

#[must_use]
pub fn asked(picture: ContentHash) -> PictureAsked {
    PictureAsked { picture, readers: ContentHash::of(b"readers") }
}

#[must_use]
pub fn read_step(asked: PictureAsked, step: ReadingStep, packed: &[u8]) -> PictureReading {
    let outcome = ReadingOutcome::Read { end: PageEnd::Whole };
    PictureReading { key: ReadingKey { asked, step }, outcome, packed: packed.to_vec() }
}

#[must_use]
pub fn page_read(content: ContentHash, page: u32, end: PageEnd) -> PageRecord {
    let by = ReadBy { readers: ContentHash::of(b"readers"), longest: 1540 };
    let picture = ContentHash::of(&page.to_le_bytes());
    let drawing = PageDrawing { version: DRAWN_AT_FIRST, area: PageArea::WHOLE };
    PageRecord { key: PageKey { content, page, part: 0 }, drawing, by, outcome: PageOutcome::Read { picture, end } }
}

pub fn unopened(packed: &[u8]) -> Result<Vec<u8>, Damaged> {
    Ok(packed.to_vec())
}

pub fn page_writer<'a>(
    files: &'a dyn Files,
    folder: &Path,
    id: u64,
    deadline: Deadline,
) -> Result<PageLayerWriter<'a>, Failure> {
    let name = pages_name(id);
    let spools = PageLayerWriter::SPOOLS.map(|tag| Spool::new(files, drafted(folder, &format!("{name}.{tag}"))));
    PageLayerWriter::begin(files.create(&drafted(folder, &name))?, spools, deadline)
}

pub fn page_layer(files: &dyn Files, folder: &Path, id: u64, imprint: Imprint) -> Result<Layered, Failure> {
    promote(files, folder, &pages_name(id))?;
    Ok(Layered { id, imprint })
}

pub fn put_pages(
    files: &dyn Files,
    folder: &Path,
    id: u64,
    rows: &PageRows,
    deadline: Deadline,
) -> Result<Layered, Failure> {
    let mut writer = page_writer(files, folder, id, deadline)?;
    rows.documents.values().try_for_each(|document| writer.note(document))?;
    rows.pages.values().try_for_each(|page| writer.keep(page))?;
    rows.readings.values().try_for_each(|reading| writer.keep_reading(reading))?;
    page_layer(files, folder, id, writer.finish()?)
}
