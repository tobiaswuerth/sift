use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageEnd, PageView};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::hashed::HeadedRows;
use crate::indexed::Indexed;
use crate::manifest::{read_hash, read_optional_hash, write_optional_hash};
use crate::stack::Sortable;
use crate::table::{KeyCoded, Rowed};
use crate::totals::{PageSum, PageTotals};

const OUTCOME_READ: u8 = 2;
const OUTCOME_REFUSED: u8 = 3;
const OUTCOME_OWED: u8 = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagedDocument {
    pub content: ContentHash,
    pub refused_by: Option<ContentHash>,
    pub pages: u64,
    pub without: u64,
    pub unread: u64,
    pub cause: String,
    pub left_out: u64,
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
    pub owed: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct PageKey {
    pub content: ContentHash,
    pub page: u32,
    pub part: u32,
}

impl PageKey {
    #[must_use]
    pub const fn of(content: ContentHash, view: &PageView) -> Self {
        Self { content, page: view.page, part: view.part }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadBy {
    pub readers: ContentHash,
    pub longest: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageOutcome {
    Read { picture: ContentHash, end: PageEnd },
    Refused { picture: Option<ContentHash>, reason: String },
    Owed { picture: ContentHash },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageDrawing {
    pub version: u64,
    pub area: PageArea,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRecord {
    pub key: PageKey,
    pub drawing: PageDrawing,
    pub by: ReadBy,
    pub outcome: PageOutcome,
}

impl ReadBy {
    pub(crate) fn write(self, writer: &mut Writer) {
        writer.raw(self.readers.bytes());
        writer.number(u64::from(self.longest));
    }

    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        Ok(Self { readers: read_hash(reader)?, longest: u16::try_from(reader.small()?)? })
    }
}

impl KeyCoded for PageKey {
    fn write_key(&self, writer: &mut Writer) {
        writer.raw(self.content.bytes());
        writer.number(u64::from(self.page));
        writer.number(u64::from(self.part));
    }

    fn read_key(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        Ok(Self { content: read_hash(reader)?, page: reader.small()?, part: reader.small()? })
    }
}

impl PageRecord {
    #[must_use]
    pub const fn picture(&self) -> Option<&ContentHash> {
        match &self.outcome {
            PageOutcome::Read { picture, .. } | PageOutcome::Owed { picture } => Some(picture),
            PageOutcome::Refused { picture, .. } => picture.as_ref(),
        }
    }
}

impl PagedDocument {
    #[must_use]
    pub fn told(self, records: &[PageRecord]) -> Self {
        let mut told = Self { read: 0, cut: 0, refused: 0, ..self };
        for record in records {
            let count = match &record.outcome {
                PageOutcome::Read { end: PageEnd::Whole, .. } => &mut told.read,
                PageOutcome::Read { end: PageEnd::AtBound | PageEnd::InLoop, .. } => &mut told.cut,
                PageOutcome::Refused { .. } => &mut told.refused,
                PageOutcome::Owed { .. } => continue,
            };
            *count = count.saturating_add(1);
        }
        told
    }

    #[must_use]
    pub const fn totals(&self) -> PageTotals {
        PageTotals {
            textless: PageSum::of(self.without),
            unread: PageSum::of(self.unread),
            owed: PageSum::of(self.owed),
            read: self.read,
            cut: self.cut,
            refused: self.refused,
            left_out: PageSum::of(self.left_out),
        }
    }
}

impl Sortable for PagedDocument {
    type Key = ContentHash;

    fn key(&self) -> &ContentHash {
        &self.content
    }
}

impl Rowed for PagedDocument {
    const SECTIONS: HeadedRows = HeadedRows { rows: "documents", heads: "document-blocks" };

    fn write_rest(&self, writer: &mut Writer) {
        write_optional_hash(writer, self.refused_by.as_ref());
        let read = [self.read, self.cut, self.refused, self.owed];
        for count in [self.pages, self.without, self.unread, self.left_out].into_iter().chain(read) {
            writer.number(count);
        }
        writer.text(&self.cause);
    }

    fn read_rest(key: ContentHash, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let refused_by = read_optional_hash(reader)?;
        let (pages, without) = (reader.number()?, reader.number()?);
        let (unread, left_out) = (reader.number()?, reader.number()?);
        let (read, cut) = (reader.number()?, reader.number()?);
        let (refused, owed) = (reader.number()?, reader.number()?);
        let cause = reader.text()?.to_owned();
        Ok(Self { content: key, refused_by, pages, without, unread, cause, left_out, read, cut, refused, owed })
    }
}

pub(crate) fn write_area(writer: &mut Writer, area: PageArea) {
    writer.raw(&[area.left(), area.bottom(), area.right(), area.top()]);
}

pub(crate) fn read_area(reader: &mut Reader<'_>) -> Result<PageArea, Damaged> {
    let (left, bottom, right, top) = (reader.byte()?, reader.byte()?, reader.byte()?, reader.byte()?);
    PageArea::new(left, bottom, right, top).ok_or(Damaged)
}

impl Sortable for PageRecord {
    type Key = PageKey;

    fn key(&self) -> &PageKey {
        &self.key
    }
}

impl Rowed for PageRecord {
    const SECTIONS: HeadedRows = HeadedRows { rows: "pages", heads: "page-blocks" };

    fn write_rest(&self, writer: &mut Writer) {
        let Self { by, drawing, outcome, .. } = self;
        by.write(writer);
        match outcome {
            PageOutcome::Owed { picture } => {
                writer.byte(OUTCOME_OWED);
                writer.raw(picture.bytes());
            }
            PageOutcome::Read { picture, end } => {
                writer.byte(OUTCOME_READ);
                writer.raw(picture.bytes());
                writer.byte(end.tag());
            }
            PageOutcome::Refused { picture, reason } => {
                writer.byte(OUTCOME_REFUSED);
                write_optional_hash(writer, picture.as_ref());
                writer.text(reason);
            }
        }
        writer.number(drawing.version);
        write_area(writer, drawing.area);
    }

    fn read_rest(key: PageKey, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let by = ReadBy::read(reader)?;
        let outcome = match reader.byte()? {
            OUTCOME_OWED => PageOutcome::Owed { picture: read_hash(reader)? },
            OUTCOME_READ => PageOutcome::Read { picture: read_hash(reader)?, end: PageEnd::of(reader.byte()?)? },
            OUTCOME_REFUSED => {
                PageOutcome::Refused { picture: read_optional_hash(reader)?, reason: reader.text()?.to_owned() }
            }
            _ => return Err(Damaged),
        };
        let drawing = PageDrawing { version: reader.number()?, area: read_area(reader)? };
        Ok(Self { key, drawing, by, outcome })
    }
}

impl Indexed for PageRecord {
    const INDEX: HeadedRows = HeadedRows { rows: "pictures", heads: "picture-blocks" };

    fn hash(&self) -> Option<&ContentHash> {
        self.picture()
    }
}
