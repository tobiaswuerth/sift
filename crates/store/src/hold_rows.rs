use std::collections::BTreeMap;
use std::ops::Range;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::{PageToRead, PageView, ReadingCause};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::entries::{Entry, Stamp, State, read_conversion, write_conversion};
use crate::hashed::HeadedRows;
use crate::indexed::Indexed;
use crate::manifest::{Conversion, read_hash};
use crate::records::{PageKey, ReadBy, read_area, write_area};
use crate::stack::Sortable;
use crate::table::Rowed;

const PATH_RELEASED: u8 = 0;
const PATH_HELD: u8 = 1;
const PATH_UNFOLDS: u8 = 2;
const DRAWN_NOTHING: u8 = 0;
const DRAWN_PICTURE: u8 = 1;
const DRAWN_LATER: u8 = 2;
const PAGES_TO_DRAW: u8 = 0;
const PAGES_DRAWN: u8 = 1;
const PAGES_DRAWN_IN_PART: u8 = 2;
const CONVERTED_BEFORE: u8 = 0;
const CONVERTED_HERE: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldPath {
    pub path: String,
    pub stamp: Stamp,
    pub content: ContentHash,
    pub unfolds: Option<Conversion>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldDocument {
    pub content: ContentHash,
    pub converter: Conversion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawnBy {
    pub drawing: u64,
    pub by: ReadBy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrawnAs {
    Picture { hash: ContentHash },
    Nothing { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedPage {
    pub page: PageToRead,
    pub drawn: Option<DrawnAs>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldPages {
    pub drawn: Option<DrawnBy>,
    pub listed: Vec<ListedPage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewHold {
    pub document: HeldDocument,
    pub pages: HeldPages,
    pub converted: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagesDrawn {
    pub document: HeldDocument,
    pub drawn: DrawnBy,
    pub pages: u64,
    pub all: bool,
    pub listed: BTreeMap<PageKey, ListedPage>,
}

pub(crate) enum PathRow {
    Released { path: String },
    Held(HeldPath),
}

pub(crate) struct DocumentRow {
    pub(crate) document: HeldDocument,
    pub(crate) drawn: Option<DrawnBy>,
    pub(crate) all_drawn: bool,
    pub(crate) pages: u64,
    pub(crate) packed: Option<Range<u64>>,
}

pub(crate) struct ListedRow {
    pub(crate) key: PageKey,
    pub(crate) listed: ListedPage,
}

impl HeldPath {
    #[must_use]
    pub fn of(entry: &Entry) -> Option<Self> {
        let (stamp, content) = (entry.state.stamp()?, *entry.state.content()?);
        let unfolds = if let State::Unfolded { converter, .. } = &entry.state { Some(converter.clone()) } else { None };
        Some(Self { path: entry.path.clone(), stamp, content, unfolds })
    }

    #[must_use]
    pub fn entry(self) -> Entry {
        let Self { path, stamp: Stamp { size, changed }, content, unfolds } = self;
        let whole = State::Entered { size, changed, content: Some(content) };
        let state = unfolds.map_or(whole, |converter| State::Unfolded { size, changed, content, converter });
        Entry { path, state }
    }
}

impl DrawnBy {
    #[must_use]
    pub const fn draws_like(&self, other: &Self) -> bool {
        self.drawing == other.drawing && self.by.longest == other.by.longest
    }
}

impl ListedPage {
    #[must_use]
    pub const fn picture(&self) -> Option<&ContentHash> {
        if let Some(DrawnAs::Picture { hash }) = &self.drawn { Some(hash) } else { None }
    }
}

impl HeldPages {
    #[must_use]
    pub fn to_draw(pages: Vec<PageToRead>) -> Self {
        let later = |page| ListedPage { page, drawn: None };
        Self { drawn: None, listed: pages.into_iter().map(later).collect() }
    }

    fn all_drawn(&self) -> bool {
        self.drawn.is_some() && self.listed.iter().all(|listed| listed.drawn.is_some())
    }
}

impl PagesDrawn {
    pub fn extend(&mut self, later: Self) {
        let Self { document, drawn, pages, all, listed } = later;
        if !self.drawn.draws_like(&drawn) {
            self.listed.clear();
        }
        self.listed.extend(listed);
        (self.document, self.drawn, self.pages, self.all) = (document, drawn, pages, all);
    }
}

impl DocumentRow {
    pub(crate) fn new(hold: &NewHold, packed: Range<u64>) -> Self {
        let NewHold { document, pages, .. } = hold;
        let (drawn, all_drawn) = (pages.drawn, pages.all_drawn());
        Self { document: document.clone(), drawn, all_drawn, pages: wide(pages.listed.len()), packed: Some(packed) }
    }

    pub(crate) fn drawn(drawn: &PagesDrawn) -> Self {
        let PagesDrawn { document, drawn, pages, all, .. } = drawn;
        Self { document: document.clone(), drawn: Some(*drawn), all_drawn: *all, pages: *pages, packed: None }
    }
}

impl ListedRow {
    pub(crate) fn of(content: ContentHash, listed: &ListedPage) -> Self {
        Self { key: PageKey::of(content, &listed.page.view), listed: listed.clone() }
    }
}

impl Sortable for PathRow {
    type Key = String;

    fn key(&self) -> &String {
        match self {
            Self::Released { path } | Self::Held(HeldPath { path, .. }) => path,
        }
    }
}

impl Rowed for PathRow {
    const SECTIONS: HeadedRows = HeadedRows { rows: "paths", heads: "path-blocks" };

    fn write_rest(&self, writer: &mut Writer) {
        let Self::Held(HeldPath { stamp, content, unfolds, .. }) = self else { return writer.byte(PATH_RELEASED) };
        writer.byte(if unfolds.is_some() { PATH_UNFOLDS } else { PATH_HELD });
        writer.number(stamp.size);
        writer.number(stamp.changed);
        writer.raw(content.bytes());
        if let Some(converter) = unfolds {
            write_conversion(writer, converter);
        }
    }

    fn read_rest(key: String, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let kind = reader.byte()?;
        match kind {
            PATH_RELEASED => Ok(Self::Released { path: key }),
            PATH_HELD | PATH_UNFOLDS => {
                let stamp = Stamp { size: reader.number()?, changed: reader.number()? };
                let content = read_hash(reader)?;
                let unfolds = if kind == PATH_UNFOLDS { Some(read_conversion(reader)?) } else { None };
                Ok(Self::Held(HeldPath { path: key, stamp, content, unfolds }))
            }
            _ => Err(Damaged),
        }
    }
}

impl Indexed for PathRow {
    const INDEX: HeadedRows = HeadedRows { rows: "holders", heads: "holder-blocks" };

    fn hash(&self) -> Option<&ContentHash> {
        match self {
            Self::Released { .. } => None,
            Self::Held(held) => Some(&held.content),
        }
    }
}

impl Sortable for DocumentRow {
    type Key = ContentHash;

    fn key(&self) -> &ContentHash {
        &self.document.content
    }
}

impl Rowed for DocumentRow {
    const SECTIONS: HeadedRows = HeadedRows { rows: "documents", heads: "document-blocks" };

    fn write_rest(&self, writer: &mut Writer) {
        write_conversion(writer, &self.document.converter);
        let drawn = if self.all_drawn { PAGES_DRAWN } else { PAGES_DRAWN_IN_PART };
        writer.byte(if self.drawn.is_some() { drawn } else { PAGES_TO_DRAW });
        if let Some(DrawnBy { drawing, by }) = self.drawn {
            writer.number(drawing);
            by.write(writer);
        }
        writer.number(self.pages);
        writer.byte(if self.packed.is_some() { CONVERTED_HERE } else { CONVERTED_BEFORE });
        if let Some(packed) = &self.packed {
            writer.number(packed.start);
            writer.number(packed.end);
        }
    }

    fn read_rest(key: ContentHash, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let document = HeldDocument { content: key, converter: read_conversion(reader)? };
        let kind = reader.byte()?;
        let drawn = match kind {
            PAGES_TO_DRAW => None,
            PAGES_DRAWN | PAGES_DRAWN_IN_PART => Some(DrawnBy { drawing: reader.number()?, by: ReadBy::read(reader)? }),
            _ => return Err(Damaged),
        };
        let pages = reader.number()?;
        let packed = match reader.byte()? {
            CONVERTED_BEFORE => None,
            CONVERTED_HERE => Some(reader.number()?..reader.number()?),
            _ => return Err(Damaged),
        };
        Ok(Self { document, drawn, all_drawn: kind == PAGES_DRAWN, pages, packed })
    }
}

impl Sortable for ListedRow {
    type Key = PageKey;

    fn key(&self) -> &PageKey {
        &self.key
    }
}

impl Rowed for ListedRow {
    const SECTIONS: HeadedRows = HeadedRows { rows: "listed", heads: "listed-blocks" };

    fn write_rest(&self, writer: &mut Writer) {
        let PageToRead { view, cause, above } = self.listed.page;
        write_area(writer, view.area);
        writer.byte(cause.tag());
        writer.number(u64::from(above));
        match &self.listed.drawn {
            None => writer.byte(DRAWN_LATER),
            Some(DrawnAs::Nothing { reason }) => {
                writer.byte(DRAWN_NOTHING);
                writer.text(reason);
            }
            Some(DrawnAs::Picture { hash }) => {
                writer.byte(DRAWN_PICTURE);
                writer.raw(hash.bytes());
            }
        }
    }

    fn read_rest(key: PageKey, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let view = PageView { page: key.page, part: key.part, area: read_area(reader)? };
        let page = PageToRead { view, cause: ReadingCause::of(reader.byte()?)?, above: reader.small()? };
        let drawn = match reader.byte()? {
            DRAWN_LATER => None,
            DRAWN_NOTHING => Some(DrawnAs::Nothing { reason: reader.text()?.to_owned() }),
            DRAWN_PICTURE => Some(DrawnAs::Picture { hash: read_hash(reader)? }),
            _ => return Err(Damaged),
        };
        Ok(Self { key, listed: ListedPage { page, drawn } })
    }
}

impl Indexed for ListedRow {
    const INDEX: HeadedRows = HeadedRows { rows: "pictures", heads: "picture-blocks" };

    fn hash(&self) -> Option<&ContentHash> {
        self.listed.picture()
    }
}
