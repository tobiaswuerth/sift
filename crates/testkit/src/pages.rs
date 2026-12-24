use std::collections::BTreeMap;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageEnd, PageTask};
use sift_core::time::Deadline;
use sift_core::wire::Damaged;
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Layered, pages_name};
use sift_store::page_layer::{PAGE_SPOOLS, PageLayerWriter};
use sift_store::publish::{drafted, promote};
use sift_store::records::{PageDrawing, PageKey, PageOutcome, PageRecord, PagedDocument, ReadBy};
use sift_store::spool::Spool;

use crate::converter::DRAWN_AT_FIRST;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedPage {
    pub record: PageRecord,
    pub packed: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageRows {
    pub documents: BTreeMap<ContentHash, PagedDocument>,
    pub pages: BTreeMap<PageKey, PackedPage>,
}

impl PageRows {
    pub fn note(&mut self, document: PagedDocument) {
        self.documents.insert(document.content, document);
    }

    pub fn keep(&mut self, record: PageRecord, packed: &[u8]) {
        self.pages.insert(record.key, PackedPage { record, packed: packed.to_vec() });
    }
}

#[must_use]
pub fn page_read(content: ContentHash, page: u32, end: PageEnd) -> PageRecord {
    let by = ReadBy { model: ContentHash::of(b"reader"), longest: 1540, task: PageTask::Page };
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
    let spools = PAGE_SPOOLS.map(|tag| Spool::new(files, drafted(folder, &format!("{name}.{tag}"))));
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
    rows.pages.values().try_for_each(|page| writer.keep(page.record.clone(), &page.packed))?;
    page_layer(files, folder, id, writer.finish()?)
}
