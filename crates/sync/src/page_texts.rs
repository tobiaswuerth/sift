use std::collections::{BTreeMap, BTreeSet};

use sift_convert::{FigureRead, FileRead, PageRead};
use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::{PageToRead, PageView};
use sift_index::collection::Collection;
use sift_proto::reading::PageText;
use sift_store::failure::Failure;
use sift_store::holds::{DrawnAs, DrawnBy, HeldPages, ListedPage};
use sift_store::readings::PictureAsked;
use sift_store::records::{PageDrawing, PageKey, PageOutcome, PageRecord, ReadBy};

use crate::picture_readings::{PageSaid, WholeReading};
use crate::unpublished_readings::UnpublishedReadings;

const MOST_WOVEN: u64 = 32 << 20;

#[derive(Default)]
pub(crate) struct PageTexts {
    pub(crate) file: FileRead,
    pub(crate) records: Vec<PageRecord>,
    pub(crate) left_out: u64,
    pub(crate) lacking: u64,
    pub(crate) unread: Vec<ContentHash>,
    shown: BTreeSet<ContentHash>,
    woven: u64,
}

pub(crate) struct ReadingsKnown<'a> {
    pub(crate) collection: &'a Collection,
    pub(crate) unpublished: &'a UnpublishedReadings,
    pub(crate) content: ContentHash,
    pub(crate) drawing: u64,
    pub(crate) earlier: BTreeMap<PageKey, PageRecord>,
}

#[derive(Clone, Copy)]
struct ReadAs {
    by: ReadBy,
    drawing: u64,
}

struct SaidBy {
    by: ReadBy,
    said: PageSaid,
}

impl PageTexts {
    fn weave(&mut self, page: &PageToRead, picture: ContentHash, read: PageText) {
        let PageToRead { view, cause, above } = *page;
        let PageText { text, end } = read;
        if view.part > 0 && !self.shown.insert(picture) {
            return;
        }
        let woven = self.woven.saturating_add(wide(text.len()));
        if woven > MOST_WOVEN {
            self.left_out = self.left_out.saturating_add(1);
            return;
        }
        self.woven = woven;
        if view.part == 0 {
            self.file.pages.insert(view.page, PageRead { cause, end, text });
        } else {
            self.file.figures.entry(view.page).or_default().push(FigureRead { above, end, text });
        }
    }
}

const fn record(content: ContentHash, view: &PageView, read_as: ReadAs, outcome: PageOutcome) -> PageRecord {
    let drawing = PageDrawing { version: read_as.drawing, area: view.area };
    PageRecord { key: PageKey::of(content, view), drawing, by: read_as.by, outcome }
}

fn said(library: &ReadingsKnown<'_>, picture: ContentHash, readers: ContentHash) -> Result<Option<PageSaid>, Failure> {
    Ok(library.unpublished.said(library.collection, &PictureAsked { picture, readers })?.whole())
}

fn whole(
    library: &ReadingsKnown<'_>,
    picture: ContentHash,
    readers: ContentHash,
) -> Result<Option<WholeReading>, Failure> {
    library.unpublished.whole(library.collection, &PictureAsked { picture, readers })
}

fn worded_before(library: &ReadingsKnown<'_>, view: &PageView, by: ReadBy) -> Result<Option<ContentHash>, Failure> {
    let Some(picture) = library.recorded(view).and_then(PageRecord::picture).copied() else { return Ok(None) };
    let known = library.known(view, picture, by)?;
    let worded = |one: &SaidBy| matches!(&one.said, PageSaid::Text(text) if !text.text.is_empty());
    Ok(known.filter(worded).map(|_| picture))
}

impl<'a> ReadingsKnown<'a> {
    pub(crate) fn of(
        collection: &'a Collection,
        unpublished: &'a UnpublishedReadings,
        content: ContentHash,
        drawing: u64,
    ) -> Result<Self, Failure> {
        let records = collection.snapshot().pages().records(collection.working(), &content)?;
        let earlier = records.into_iter().map(|record| (record.key, record)).collect();
        Ok(Self { collection, unpublished, content, drawing, earlier })
    }

    fn recorded(&self, view: &PageView) -> Option<&PageRecord> {
        self.earlier.get(&PageKey::of(self.content, view)).filter(|record| record.drawing.area == view.area)
    }

    pub(crate) fn drawn_before(&self, to_read: &[PageToRead], by: ReadBy) -> Option<Vec<ListedPage>> {
        let now = DrawnBy { drawing: self.drawing, by };
        let same = |record: &&PageRecord| now.draws_like(&DrawnBy { drawing: record.drawing.version, by: record.by });
        let listed = |page: &PageToRead| {
            let record = self.recorded(&page.view).filter(same)?;
            let drawn = match &record.outcome {
                PageOutcome::Read { picture, .. }
                | PageOutcome::Owed { picture }
                | PageOutcome::Refused { picture: Some(picture), .. } => DrawnAs::Picture { hash: *picture },
                PageOutcome::Refused { picture: None, reason } => DrawnAs::Nothing { reason: reason.clone() },
            };
            Some(ListedPage { page: *page, drawn: Some(drawn) })
        };
        to_read.iter().map(listed).collect()
    }

    fn read_by(&self, view: &PageView, picture: ContentHash, by: ReadBy) -> Result<Option<ReadBy>, Failure> {
        if whole(self, picture, by.readers)?.is_some() {
            return Ok(Some(by));
        }
        let read = |record: &&PageRecord| matches!(&record.outcome, PageOutcome::Read { picture: shown, .. } if *shown == picture);
        let Some(earlier) = self.recorded(view).filter(read) else { return Ok(None) };
        Ok((whole(self, picture, earlier.by.readers)? == Some(WholeReading::Text)).then_some(earlier.by))
    }

    fn known(&self, view: &PageView, picture: ContentHash, by: ReadBy) -> Result<Option<SaidBy>, Failure> {
        let Some(by) = self.read_by(view, picture, by)? else { return Ok(None) };
        Ok(said(self, picture, by.readers)?.map(|said| SaidBy { by, said }))
    }

    pub(crate) fn lacks(&self, view: &PageView, picture: ContentHash, by: ReadBy) -> Result<bool, Failure> {
        Ok(self.read_by(view, picture, by)?.is_none())
    }

    fn take(
        &self,
        texts: &mut PageTexts,
        page: &PageToRead,
        picture: ContentHash,
        read_as: ReadAs,
    ) -> Result<(), Failure> {
        let Some(SaidBy { by, said }) = self.known(&page.view, picture, read_as.by)? else {
            texts.lacking = texts.lacking.saturating_add(1);
            texts.unread.push(picture);
            texts.records.push(record(self.content, &page.view, read_as, PageOutcome::Owed { picture }));
            return Ok(());
        };
        let outcome = match &said {
            PageSaid::Text(text) => PageOutcome::Read { picture, end: text.end },
            PageSaid::Refused(reason) => PageOutcome::Refused { picture: Some(picture), reason: reason.clone() },
        };
        texts.records.push(record(self.content, &page.view, ReadAs { by, ..read_as }, outcome));
        if let PageSaid::Text(text) = said {
            texts.weave(page, picture, text);
        }
        Ok(())
    }

    pub(crate) fn read(&self, listed: &[ListedPage], by: ReadBy) -> Result<PageTexts, Failure> {
        let (mut texts, read_as) = (PageTexts::default(), ReadAs { by, drawing: self.drawing });
        for ListedPage { page, drawn } in listed {
            match drawn {
                Some(DrawnAs::Picture { hash }) => self.take(&mut texts, page, *hash, read_as)?,
                Some(DrawnAs::Nothing { reason }) => self.take_undrawn(&mut texts, page, reason, read_as)?,
                None => self.take_earlier(&mut texts, page)?,
            }
        }
        Ok(texts)
    }

    fn take_undrawn(
        &self,
        texts: &mut PageTexts,
        page: &PageToRead,
        reason: &str,
        read_as: ReadAs,
    ) -> Result<(), Failure> {
        if let Some(picture) = worded_before(self, &page.view, read_as.by)? {
            return self.take(texts, page, picture, read_as);
        }
        let outcome = PageOutcome::Refused { picture: None, reason: reason.to_owned() };
        let nobody = ReadBy { readers: ContentHash::default(), ..read_as.by };
        texts.records.push(record(self.content, &page.view, ReadAs { by: nobody, ..read_as }, outcome));
        Ok(())
    }

    fn take_earlier(&self, texts: &mut PageTexts, page: &PageToRead) -> Result<(), Failure> {
        let Some(record) = self.recorded(&page.view) else {
            texts.lacking = texts.lacking.saturating_add(1);
            return Ok(());
        };
        let older = record.drawing.version != self.drawing;
        texts.lacking = texts.lacking.saturating_add(u64::from(older));
        if let PageOutcome::Read { picture, .. } | PageOutcome::Owed { picture } = record.outcome {
            let read_as = ReadAs { by: record.by, drawing: record.drawing.version };
            return self.take(texts, page, picture, read_as);
        }
        texts.records.push(record.clone());
        Ok(())
    }
}

pub(crate) fn pages_lacking(library: &ReadingsKnown<'_>, listed: &[ListedPage], by: ReadBy) -> Result<u64, Failure> {
    let mut lacking = 0_u64;
    for ListedPage { page, drawn } in listed {
        let lacks = match drawn {
            Some(DrawnAs::Picture { hash }) => library.lacks(&page.view, *hash, by)?,
            Some(DrawnAs::Nothing { .. }) => false,
            None => true,
        };
        lacking = lacking.saturating_add(u64::from(lacks));
    }
    Ok(lacking)
}

pub(crate) fn still_drawn(held: HeldPages, now: DrawnBy) -> Vec<ListedPage> {
    let same = held.drawn.is_some_and(|drawn| drawn.draws_like(&now));
    held.listed.into_iter().map(|listed| ListedPage { drawn: listed.drawn.filter(|_| same), ..listed }).collect()
}

pub(crate) fn pages_left(library: &ReadingsKnown<'_>, held: HeldPages, now: Option<ReadBy>) -> Result<u64, Failure> {
    let Some(by) = now.or_else(|| held.drawn.map(|drawn| drawn.by)) else { return Ok(wide(held.listed.len())) };
    pages_lacking(library, &still_drawn(held, DrawnBy { drawing: library.drawing, by }), by)
}
