use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::{PageEnd, PageTask, PageToRead, ReadingCause};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::manifest::content;
use crate::stack::Sortable;
use crate::table::Rowed;
use crate::totals::{PageSum, PageTotals};

const OUTCOME_READ: u8 = 0;
const OUTCOME_REFUSED: u8 = 1;
const PLACED_AT_FIRST: u64 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSpan {
    pub first: u32,
    pub last: u32,
    pub cause: ReadingCause,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagedDocument {
    pub content: ContentHash,
    pub pages: u64,
    pub without: u64,
    pub unread: u64,
    pub cause: String,
    pub waiting: Vec<PageSpan>,
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
    pub placed: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct PageKey {
    pub content: ContentHash,
    pub page: u32,
    pub part: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadBy {
    pub model: ContentHash,
    pub longest: u16,
    pub task: PageTask,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageOutcome {
    Read { picture: ContentHash, end: PageEnd },
    Refused { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRecord {
    pub key: PageKey,
    pub by: ReadBy,
    pub outcome: PageOutcome,
}

pub(crate) struct KeptPage {
    pub(crate) record: PageRecord,
    pub(crate) text: Range<u64>,
}

impl PageSpan {
    fn count(&self) -> u64 {
        u64::from(self.last.saturating_sub(self.first)).saturating_add(1)
    }
}

impl PagedDocument {
    #[must_use]
    pub fn awaiting(self, to_read: &[PageToRead], kept: &[PageRecord]) -> Self {
        let mut waiting = Vec::new();
        for page in to_read {
            await_page(&mut waiting, *page);
        }
        let asked: BTreeSet<u32> = to_read.iter().map(|page| page.number).collect();
        let known = outcomes(kept).into_iter().filter(|(page, _)| asked.contains(page)).collect();
        Self { waiting, ..self }.told(&known)
    }

    #[must_use]
    pub fn advanced(self, records: &[PageRecord]) -> Self {
        self.told(&outcomes(records))
    }

    fn told(self, known: &Outcomes<'_>) -> Self {
        let waiting = self.waiting.iter().flat_map(|span| left_of(*span, known)).collect();
        let mut told = Self { waiting, read: 0, cut: 0, refused: 0, ..self };
        for outcome in known.values() {
            let count = match outcome {
                PageOutcome::Read { end: PageEnd::Whole, .. } => &mut told.read,
                PageOutcome::Read { end: PageEnd::AtBound | PageEnd::InLoop, .. } => &mut told.cut,
                PageOutcome::Refused { .. } => &mut told.refused,
            };
            *count = count.saturating_add(1);
        }
        told
    }

    #[must_use]
    pub fn totals(&self) -> PageTotals {
        PageTotals {
            textless: PageSum::of(self.without),
            unread: PageSum::of(self.unread),
            waiting: PageSum::of(self.waiting.iter().map(PageSpan::count).fold(0, u64::saturating_add)),
            read: self.read,
            cut: self.cut,
            refused: self.refused,
            to_place: PageSum::of(self.to_place()),
        }
    }

    #[must_use]
    pub fn to_place(&self) -> u64 {
        let read = self.read.saturating_add(self.cut);
        let enough = read >= PLACED_AT_FIRST.max(self.placed.saturating_mul(2));
        if enough || self.waiting.is_empty() { read.saturating_sub(self.placed) } else { 0 }
    }
}

type Outcomes<'a> = BTreeMap<u32, &'a PageOutcome>;

fn outcomes(records: &[PageRecord]) -> Outcomes<'_> {
    let whole = records.iter().filter(|record| record.key.part == 0);
    whole.map(|record| (record.key.page, &record.outcome)).collect()
}

fn left_of(span: PageSpan, known: &Outcomes<'_>) -> Vec<PageSpan> {
    let (mut left, mut next) = (Vec::new(), Some(span.first));
    for page in known.range(span.first..=span.last).map(|(page, _)| *page) {
        left.extend(next.filter(|first| *first < page).map(|first| PageSpan {
            first,
            last: page.saturating_sub(1),
            ..span
        }));
        next = page.checked_add(1);
    }
    left.extend(next.filter(|first| *first <= span.last).map(|first| PageSpan { first, ..span }));
    left
}

fn await_page(waiting: &mut Vec<PageSpan>, page: PageToRead) {
    let PageToRead { number, cause } = page;
    match waiting.last_mut().filter(|span| span.cause == cause && span.last.checked_add(1) == Some(number)) {
        Some(span) => span.last = number,
        None => waiting.push(PageSpan { first: number, last: number, cause }),
    }
}

impl Sortable for PagedDocument {
    type Key = ContentHash;

    fn key(&self) -> &ContentHash {
        &self.content
    }
}

impl Rowed for PagedDocument {
    const ROWS: &'static str = "documents";
    const HEADS: &'static str = "document-blocks";

    fn write_key(key: &ContentHash, writer: &mut Writer) {
        writer.raw(key.bytes());
    }

    fn read_key(reader: &mut Reader<'_>) -> Result<ContentHash, Damaged> {
        content(reader.raw(32)?)
    }

    fn write_rest(&self, writer: &mut Writer) {
        for count in [self.pages, self.without, self.unread, self.read, self.cut, self.refused, self.placed] {
            writer.number(count);
        }
        writer.text(&self.cause);
        writer.number(wide(self.waiting.len()));
        for span in &self.waiting {
            writer.number(u64::from(span.first));
            writer.number(u64::from(span.last));
            writer.byte(span.cause.tag());
        }
    }

    fn read_rest(key: ContentHash, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let (pages, without, unread) = (reader.number()?, reader.number()?, reader.number()?);
        let (read, cut) = (reader.number()?, reader.number()?);
        let (refused, placed) = (reader.number()?, reader.number()?);
        let cause = reader.text()?.to_owned();
        let mut waiting: Vec<PageSpan> = Vec::new();
        for _ in 0..reader.number()? {
            let span =
                PageSpan { first: reader.small()?, last: reader.small()?, cause: ReadingCause::of(reader.byte()?)? };
            let before = waiting.last().map_or(0, |earlier| earlier.last);
            if span.first <= before || span.last < span.first {
                return Err(Damaged);
            }
            waiting.push(span);
        }
        Ok(Self { content: key, pages, without, unread, cause, waiting, read, cut, refused, placed })
    }
}

impl Sortable for KeptPage {
    type Key = PageKey;

    fn key(&self) -> &PageKey {
        &self.record.key
    }
}

impl Rowed for KeptPage {
    const ROWS: &'static str = "pages";
    const HEADS: &'static str = "page-blocks";

    fn write_key(key: &PageKey, writer: &mut Writer) {
        writer.raw(key.content.bytes());
        writer.number(u64::from(key.page));
        writer.number(u64::from(key.part));
    }

    fn read_key(reader: &mut Reader<'_>) -> Result<PageKey, Damaged> {
        Ok(PageKey { content: content(reader.raw(32)?)?, page: reader.small()?, part: reader.small()? })
    }

    fn write_rest(&self, writer: &mut Writer) {
        let PageRecord { by, outcome, .. } = &self.record;
        writer.raw(by.model.bytes());
        writer.number(u64::from(by.longest));
        writer.byte(by.task.tag());
        match outcome {
            PageOutcome::Read { picture, end } => {
                writer.byte(OUTCOME_READ);
                writer.raw(picture.bytes());
                writer.byte(end.tag());
            }
            PageOutcome::Refused { reason } => {
                writer.byte(OUTCOME_REFUSED);
                writer.text(reason);
            }
        }
        writer.number(self.text.start);
        writer.number(self.text.end);
    }

    fn read_rest(key: PageKey, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let model = content(reader.raw(32)?)?;
        let by = ReadBy { model, longest: u16::try_from(reader.small()?)?, task: PageTask::of(reader.byte()?)? };
        let outcome = match reader.byte()? {
            OUTCOME_READ => PageOutcome::Read { picture: content(reader.raw(32)?)?, end: PageEnd::of(reader.byte()?)? },
            OUTCOME_REFUSED => PageOutcome::Refused { reason: reader.text()?.to_owned() },
            _ => return Err(Damaged),
        };
        let text = reader.number()?..reader.number()?;
        Ok(Self { record: PageRecord { key, by, outcome }, text })
    }
}
