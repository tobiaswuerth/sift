use std::collections::BTreeMap;
use std::ops::Range;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::{PageArea, PageEnd, PageTask, PageToRead, PageView, ReadingCause};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::manifest::content;
use crate::stack::Sortable;
use crate::table::Rowed;
use crate::totals::{PageSum, PageTotals};

const OUTCOME_READ: u8 = 2;
const OUTCOME_REFUSED: u8 = 3;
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
    pub drawing: u64,
    pub pages: u64,
    pub without: u64,
    pub unread: u64,
    pub cause: String,
    pub waiting: Vec<PageSpan>,
    pub figures: Vec<PageView>,
    pub left_out: u64,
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

pub(crate) struct KeptPage {
    pub(crate) record: PageRecord,
    pub(crate) text: Range<u64>,
}

impl PageKey {
    #[must_use]
    pub fn awaited_by(&self, document: &PagedDocument) -> bool {
        if self.part > 0 {
            return document.figures.binary_search_by_key(&PartAt::named(self), PartAt::of).is_ok();
        }
        let next = document.waiting.partition_point(|span| span.last < self.page);
        document.waiting.get(next).is_some_and(|span| span.first <= self.page)
    }
}

impl PageSpan {
    fn count(&self) -> u64 {
        u64::from(self.last.saturating_sub(self.first)).saturating_add(1)
    }
}

impl PagedDocument {
    #[must_use]
    pub fn awaiting(self, to_read: &[PageToRead], kept: &[PageRecord]) -> Self {
        let (whole, parts): (Vec<&PageToRead>, _) = to_read.iter().partition(|page| page.view.part == 0);
        let mut waiting = Vec::new();
        for page in whole {
            await_page(&mut waiting, page);
        }
        let figures = parts.into_iter().map(|page| page.view).collect();
        let asked: BTreeMap<PartAt, PageArea> =
            to_read.iter().map(|page| (PartAt::of(&page.view), page.view.area)).collect();
        let tells = |record: &&PageRecord| asked.get(&PartAt::named(&record.key)) == Some(&record.drawing.area);
        Self { waiting, figures, ..self }.told(&outcomes(kept.iter().filter(tells)))
    }

    #[must_use]
    pub fn advanced(self, records: &[PageRecord]) -> Self {
        let since = self.drawing;
        self.told(&outcomes(records.iter().filter(|record| record.drawing.version >= since)))
    }

    fn told(self, known: &Outcomes<'_>) -> Self {
        let waiting = self.waiting.iter().flat_map(|span| left_of(*span, known)).collect();
        let left = |view: &PageView| !known.contains_key(&PartAt::of(view));
        let figures = self.figures.iter().copied().filter(left).collect();
        let mut told = Self { waiting, figures, read: 0, cut: 0, refused: 0, ..self };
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
            waiting: PageSum::of(to_read(self)),
            read: self.read,
            cut: self.cut,
            refused: self.refused,
            to_place: PageSum::of(self.to_place()),
            left_out: PageSum::of(self.left_out),
        }
    }

    #[must_use]
    pub fn to_place(&self) -> u64 {
        let read = self.read.saturating_add(self.cut);
        let enough = read >= PLACED_AT_FIRST.max(self.placed.saturating_mul(2));
        if enough || to_read(self) == 0 { read.saturating_sub(self.placed) } else { 0 }
    }
}

fn to_read(document: &PagedDocument) -> u64 {
    document.waiting.iter().map(PageSpan::count).fold(wide(document.figures.len()), u64::saturating_add)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct PartAt {
    page: u32,
    part: u32,
}

impl PartAt {
    const fn of(view: &PageView) -> Self {
        Self { page: view.page, part: view.part }
    }

    const fn named(key: &PageKey) -> Self {
        Self { page: key.page, part: key.part }
    }
}

type Outcomes<'a> = BTreeMap<PartAt, &'a PageOutcome>;

fn outcomes<'a>(records: impl Iterator<Item = &'a PageRecord>) -> Outcomes<'a> {
    records.map(|record| (PartAt::named(&record.key), &record.outcome)).collect()
}

fn left_of(span: PageSpan, known: &Outcomes<'_>) -> Vec<PageSpan> {
    let (mut left, mut next) = (Vec::new(), Some(span.first));
    let whole = |page: u32| PartAt { page, part: 0 };
    for PartAt { page, .. } in
        known.range(whole(span.first)..=whole(span.last)).map(|(at, _)| *at).filter(|at| at.part == 0)
    {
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

fn await_page(waiting: &mut Vec<PageSpan>, page: &PageToRead) {
    let (number, cause) = (page.view.page, page.cause);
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
        writer.number(self.drawing);
        for count in [self.pages, self.without, self.unread, self.read, self.cut, self.refused] {
            writer.number(count);
        }
        writer.number(self.placed);
        writer.number(self.left_out);
        writer.text(&self.cause);
        writer.number(wide(self.waiting.len()));
        for span in &self.waiting {
            writer.number(u64::from(span.first));
            writer.number(u64::from(span.last));
            writer.byte(span.cause.tag());
        }
        writer.number(wide(self.figures.len()));
        for PageView { page, part, area } in &self.figures {
            writer.number(u64::from(*page));
            writer.number(u64::from(*part));
            write_area(writer, *area);
        }
    }

    fn read_rest(key: ContentHash, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let drawing = reader.number()?;
        let (pages, without, unread) = (reader.number()?, reader.number()?, reader.number()?);
        let (read, cut) = (reader.number()?, reader.number()?);
        let (refused, placed, left_out) = (reader.number()?, reader.number()?, reader.number()?);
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
        let mut figures: Vec<PageView> = Vec::new();
        for _ in 0..reader.number()? {
            let view = read_figure(reader)?;
            if figures.last().is_some_and(|earlier| PartAt::of(earlier) >= PartAt::of(&view)) {
                return Err(Damaged);
            }
            figures.push(view);
        }
        Ok(Self {
            content: key,
            drawing,
            pages,
            without,
            unread,
            cause,
            waiting,
            figures,
            left_out,
            read,
            cut,
            refused,
            placed,
        })
    }
}

fn read_figure(reader: &mut Reader<'_>) -> Result<PageView, Damaged> {
    let (page, part) = (reader.small()?, reader.small()?);
    let area = read_area(reader)?;
    if page > 0 && part > 0 { Ok(PageView { page, part, area }) } else { Err(Damaged) }
}

fn write_area(writer: &mut Writer, area: PageArea) {
    writer.raw(&[area.left(), area.bottom(), area.right(), area.top()]);
}

fn read_area(reader: &mut Reader<'_>) -> Result<PageArea, Damaged> {
    let (left, bottom, right, top) = (reader.byte()?, reader.byte()?, reader.byte()?, reader.byte()?);
    PageArea::new(left, bottom, right, top).ok_or(Damaged)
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
        let PageRecord { by, drawing, outcome, .. } = &self.record;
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
        writer.number(drawing.version);
        write_area(writer, drawing.area);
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
        let drawing = PageDrawing { version: reader.number()?, area: read_area(reader)? };
        let text = reader.number()?..reader.number()?;
        Ok(Self { record: PageRecord { key, drawing, by, outcome }, text })
    }
}
