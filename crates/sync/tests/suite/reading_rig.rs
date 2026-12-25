use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_convert::Converter;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::page::PageEnd;
use sift_core::time::Clock;
use sift_core::wire::Reader;
use sift_encode::{PageReader, WorkerPatience};
use sift_index::frames::restored;
use sift_proto::reading::{ReadingPlaces, SCAN_LONGEST};
use sift_store::clock::SystemClock;
use sift_store::records::{PageOutcome, PageRecord};
use sift_sync::promise::Promised;
use sift_sync::source::Source;
use sift_sync::{PagesErrand, PagesHeard, PagesReport, ReadingPlan};
use sift_testkit::clock::Still;
use sift_testkit::converter::{ConverterFake, nest};
use sift_testkit::drawer::{DrawerFake, drawers};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::pages::unopened;
use sift_testkit::reader::{PageLot, ReaderFake, page_name, whole};
use sift_testkit::reader_line::ReaderLine;

use crate::nested::{Tested, outer};
use crate::paged::scan;

pub(crate) const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) struct ReadingRig {
    pub(crate) kit: Kit,
    pub(crate) converter: Arc<ConverterFake>,
    pub(crate) drawer: Arc<DrawerFake>,
    pub(crate) line: Arc<ReaderLine>,
    pub(crate) heard: Mutex<Vec<PagesHeard>>,
    pub(crate) side_by_side: usize,
}

pub(crate) fn reading_rig(places: u32) -> Tested<ReadingRig> {
    ReadingRig::timed(places, Arc::new(SystemClock::default()), Arc::new(Still::default()))
}

impl ReadingRig {
    pub(crate) fn timed(places: u32, clock: Arc<dyn Clock>, patience: Arc<dyn Clock>) -> Tested<Self> {
        let converter = Arc::new(ConverterFake::new());
        converter.supporting("aa", "alpha", 1);
        let mut kit = Kit::timed(clock)?;
        let held: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&converter);
        kit.converter = Some(held);
        let fake = ReaderFake::with(ReadingPlaces { count: places, longest: SCAN_LONGEST });
        let line = Arc::new(ReaderLine::of(fake, WorkerPatience { clock: patience, most: PATIENCE }));
        let (drawer, heard) = (Arc::new(DrawerFake::default()), Mutex::default());
        Ok(Self { kit, converter, drawer, line, heard, side_by_side: 1 })
    }

    pub(crate) fn scanned(&self, name: &str, pages: u32) -> Tested {
        let numbers: Vec<u32> = (1..=pages).collect();
        let own = name.rsplit_once('/').map_or(name, |(_, own)| own);
        nest(&self.converter, own, vec![scan(outer(&format!("cover of {name}")), pages, &numbers)]);
        self.kit.tree.put(name, &format!("the bytes of {name}"));
        self.readable(name, pages)
    }

    pub(crate) fn readable(&self, name: &str, pages: u32) -> Tested {
        for number in 1..=pages {
            self.lot(name, number, PageLot::Read(whole(&format!("{name} text {number}"))))?;
        }
        Ok(())
    }

    pub(crate) fn lot(&self, name: &str, number: u32, lot: PageLot) -> Tested {
        self.line.fake().page(name, number, lot).map(drop).map_err(|_damaged| "a picture of a page".into())
    }

    pub(crate) fn read(&self) -> Tested<PagesReport> {
        self.read_from(self.kit.tree.as_ref())
    }

    pub(crate) fn read_from(&self, source: &dyn Source) -> Tested<PagesReport> {
        let reader: Arc<dyn Promised<dyn PageReader>> = Arc::<ReaderLine>::clone(&self.line);
        let plan = ReadingPlan { reader, drawers: drawers(&self.drawer, self.side_by_side, self.converter.drawing()) };
        let hear = |heard| locked(&self.heard).push(heard);
        Ok(PagesErrand { collection: &self.kit.collection, source, plan: &plan, hear: &hear }.read()?)
    }

    pub(crate) fn reopened(self, files: &Arc<Memory>) -> Tested<Self> {
        let converter = self.kit.converter.clone();
        let mut kit = self.kit.again(files)?;
        kit.converter = converter;
        Ok(Self { kit, ..self })
    }

    pub(crate) fn texts(&self, path: &str) -> Tested<Vec<String>> {
        let (snapshot, io) = (self.kit.collection.snapshot(), self.kit.collection.working());
        let entry = snapshot.catalog().get(io, path)?.ok_or("the document is not in the catalog")?;
        let content = entry.state.content().ok_or("the document holds no content")?;
        let mut texts = Vec::new();
        for record in snapshot.pages().records(io, content)? {
            let packed = snapshot.pages().text(io, &record.key, unopened)?.ok_or("a record of a page has a text")?;
            texts.push(shown(&record, &packed)?);
        }
        Ok(texts)
    }

    pub(crate) fn waiting(&self) -> u64 {
        self.kit.collection.snapshot().manifest().totals.waiting.pages
    }

    pub(crate) fn asked(&self) -> Vec<String> {
        self.line.fake().asked(0)
    }
}

fn shown(record: &PageRecord, packed: &[u8]) -> Tested<String> {
    let number = record.key.page;
    match &record.outcome {
        PageOutcome::Refused { reason } => Ok(format!("{number} refused: {reason}")),
        PageOutcome::Read { end: PageEnd::Whole, .. } => Ok(format!("{number}: {}", unpacked(packed)?)),
        PageOutcome::Read { .. } => Ok(format!("{number} in part: {}", unpacked(packed)?)),
    }
}

fn unpacked(packed: &[u8]) -> Tested<String> {
    let mut reader = Reader::new(packed);
    let raw = reader.number().map_err(|_damaged| "the length of a text")?;
    let head = if raw < 128 { 1 } else { 2 };
    let bytes = restored(packed.get(head..).unwrap_or_default(), raw).map_err(|_damaged| "a packed text")?;
    assert_eq!(wide(bytes.len()), raw);
    Ok(String::from_utf8(bytes)?)
}

pub(crate) fn pages_of(name: &str, numbers: impl IntoIterator<Item = u32>) -> Vec<String> {
    numbers.into_iter().map(|number| page_name(name, number)).collect()
}

pub(crate) fn texts_of(name: &str, numbers: impl IntoIterator<Item = u32>) -> Vec<String> {
    numbers.into_iter().map(|number| format!("{number}: {name} text {number}")).collect()
}
