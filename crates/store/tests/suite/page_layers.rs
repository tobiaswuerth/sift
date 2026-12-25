use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageEnd, PageView, ReadingCause};
use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{FORMAT, Layered, Manifest, pages_name};
use sift_store::pages::Pages;
use sift_store::publish::{newest, publish};
use sift_store::records::{PageKey, PageOutcome, PageRecord, PageSpan, PagedDocument};
use sift_store::totals::{PageSum, PageTotals};
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, bytes_read, largest_write};
use sift_testkit::pages::{PageRows, page_layer, page_read, page_writer, put_pages, unopened};
use sift_testkit::seeded::Seeded;

use crate::layering::{Tested, content};

const FOLDER: &str = "store";
pub(crate) const CONTENTS: u64 = 12;
const PAGES: u64 = 40;

pub(crate) struct Shelf {
    pub(crate) files: Memory,
    cache: Cache,
    deadline: Deadline,
}

impl Shelf {
    pub(crate) fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
        Self { files: Memory::from(clock), cache: Cache::new(0), deadline }
    }

    pub(crate) fn io(&self) -> Io<'_> {
        Io { files: &self.files, cache: &self.cache, deadline: self.deadline }
    }

    pub(crate) fn put(&self, id: u64, rows: &PageRows) -> Result<Layered, Failure> {
        put_pages(&self.files, Path::new(FOLDER), id, rows, self.deadline)
    }

    pub(crate) fn open(&self, named: &[Layered]) -> Result<Pages, Failure> {
        Pages::open(self.io(), Path::new(FOLDER), named, &Pages::default())
    }

    pub(crate) fn fold(
        &self,
        pages: &Pages,
        from: usize,
        id: u64,
        held: &dyn Fn(&ContentHash) -> bool,
    ) -> Result<Layered, Failure> {
        let mut writer = page_writer(&self.files, Path::new(FOLDER), id, self.deadline)?;
        pages.fold(self.io(), from, &mut |content| Ok(held(content)), &mut writer)?;
        page_layer(&self.files, Path::new(FOLDER), id, writer.finish()?)
    }

    pub(crate) fn rows(&self, pages: &Pages) -> Result<PageRows, Failure> {
        let mut rows = PageRows::default();
        pages.documents(self.io(), &mut |document| {
            rows.note(document);
            Ok(true)
        })?;
        for number in 0..CONTENTS {
            for record in pages.records(self.io(), &content(number))? {
                let packed = pages.text(self.io(), &record.key, unopened)?.unwrap_or_default();
                rows.keep(record, &packed);
            }
        }
        Ok(rows)
    }
}

fn paged(number: u64) -> PagedDocument {
    PagedDocument { content: content(number), ..PagedDocument::default() }
}

fn random_cause(seeded: &mut Seeded) -> ReadingCause {
    let causes = [ReadingCause::Wordless, ReadingCause::Unseen, ReadingCause::Garbled, ReadingCause::Pictured];
    causes.iter().copied().cycle().nth(usize::try_from(seeded.below(4)).unwrap_or(0)).unwrap_or(ReadingCause::Unseen)
}

fn random_document(seeded: &mut Seeded) -> PagedDocument {
    let (mut waiting, mut last) = (Vec::new(), 0_u32);
    for _ in 0..seeded.below(6) {
        let first = last.saturating_add(small(seeded.below(9))).saturating_add(1);
        last = first.saturating_add(small(seeded.below(300)));
        waiting.push(PageSpan { first, last, cause: random_cause(seeded) });
    }
    PagedDocument {
        content: content(seeded.below(CONTENTS)),
        drawing: seeded.draw(),
        pages: seeded.draw(),
        without: seeded.below(500),
        unread: seeded.below(3),
        cause: seeded.word().to_owned(),
        waiting,
        read: seeded.below(9),
        cut: seeded.below(9),
        refused: seeded.below(9),
        placed: seeded.below(9),
        figures: figures(seeded),
        left_out: seeded.below(9),
    }
}

fn figures(seeded: &mut Seeded) -> Vec<PageView> {
    let mut view = PageView::whole(1);
    let mut figures = Vec::new();
    for _ in 0..seeded.below(4) {
        let [left, bottom, right, top] = [0, 0, 64, 64].map(|from| small(seeded.below(64).saturating_add(from)));
        let edge = |number: u32| u8::try_from(number).unwrap_or(0);
        view.area = PageArea::new(edge(left), edge(bottom), edge(right), edge(top)).unwrap_or(PageArea::WHOLE);
        if seeded.below(2) == 0 {
            (view.page, view.part) = (view.page.saturating_add(1), 0);
        }
        view.part = view.part.saturating_add(1);
        figures.push(view);
    }
    figures
}

pub(crate) const fn drawn_totals(seeded: &mut Seeded) -> PageTotals {
    let textless = PageSum { documents: seeded.draw(), pages: seeded.draw() };
    let unread = PageSum { documents: seeded.draw(), pages: seeded.draw() };
    let waiting = PageSum { documents: seeded.draw(), pages: seeded.draw() };
    let to_place = PageSum { documents: seeded.draw(), pages: seeded.draw() };
    let left_out = PageSum { documents: seeded.draw(), pages: seeded.draw() };
    let (read, cut, refused) = (seeded.draw(), seeded.draw(), seeded.draw());
    PageTotals { textless, unread, waiting, read, cut, refused, to_place, left_out }
}

fn small(number: u64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

fn random_record(seeded: &mut Seeded) -> PageRecord {
    let end = match seeded.below(3) {
        0 => PageEnd::Whole,
        1 => PageEnd::AtBound,
        _ => PageEnd::InLoop,
    };
    let page = page_read(content(seeded.below(CONTENTS)), small(seeded.below(PAGES).saturating_add(1)), end);
    let key = PageKey { part: small(seeded.below(2)), ..page.key };
    if seeded.below(5) > 0 {
        return PageRecord { key, ..page };
    }
    PageRecord { key, outcome: PageOutcome::Refused { reason: "Bild zu groß".to_owned() }, ..page }
}

pub(crate) fn random_rows(seeded: &mut Seeded) -> PageRows {
    let mut rows = PageRows::default();
    for _ in 0..seeded.below(8) {
        rows.note(random_document(seeded));
    }
    for _ in 0..seeded.below(120) {
        let length = usize::try_from(seeded.below(900)).unwrap_or(0);
        let packed = seeded.bytes(length);
        rows.keep(random_record(seeded), &packed);
    }
    rows
}

fn overlay(model: &mut PageRows, newer: &PageRows) {
    newer.documents.values().for_each(|document| model.note(document.clone()));
    newer.pages.values().for_each(|page| model.keep(page.record.clone(), &page.packed));
}

fn assert_any_order_gives_the_rows_of_a_plain_map(seed: u64) -> Tested {
    let mut seeded = Seeded::new(seed);
    for round in 0..2 {
        let (shelf, mut model, mut named) = (Shelf::new(), PageRows::default(), Vec::new());
        for id in 1..=14 {
            let pages = shelf.open(&named)?;
            let folding = pages.due().filter(|_| seeded.below(3) > 0);
            if let Some(from) = folding.or_else(|| (seeded.below(6) == 0).then_some(named.len() / 2)) {
                let layer = shelf.fold(&pages, from, id, &|_| true)?;
                named.truncate(from);
                named.push(layer);
            } else {
                let rows = random_rows(&mut seeded);
                overlay(&mut model, &rows);
                named.push(shelf.put(id, &rows)?);
            }
            let reopened = Pages::open(shelf.io(), Path::new(FOLDER), &named, &pages)?;
            assert_eq!(shelf.rows(&reopened)?, model, "round {round}, step {id}");
        }
        for number in 0..CONTENTS {
            let pages = shelf.open(&named)?;
            let expected = model.documents.get(&content(number));
            assert_eq!(pages.document(shelf.io(), &content(number))?.as_ref(), expected, "round {round}: {number}");
        }
    }
    Ok(())
}

#[test]
fn any_order_of_writes_folds_and_reopenings_gives_the_rows_of_a_plain_map() -> Tested {
    assert_any_order_gives_the_rows_of_a_plain_map(586)
}

#[test]
fn another_order_of_writes_folds_and_reopenings_gives_the_rows_of_a_plain_map_too() -> Tested {
    assert_any_order_gives_the_rows_of_a_plain_map(587)
}

#[test]
fn four_page_layers_of_one_size_are_due_to_be_folded_and_three_are_not() -> Tested {
    let (shelf, mut named, mut due) = (Shelf::new(), Vec::new(), Vec::new());
    for id in 1..=4 {
        let mut rows = PageRows::default();
        rows.keep(page_read(content(id), 1, PageEnd::Whole), b"text");
        named.push(shelf.put(id, &rows)?);
        due.push(shelf.open(&named)?.due());
    }
    assert_eq!(due, [None, None, None, Some(0)]);
    Ok(())
}

#[test]
fn what_nobody_wrote_is_not_found() -> Tested {
    let shelf = Shelf::new();
    let mut rows = PageRows::default();
    rows.note(paged(1));
    rows.keep(page_read(content(1), 4, PageEnd::Whole), b"four");
    let pages = shelf.open(&[shelf.put(1, &rows)?])?;
    let key = |page, part| PageKey { content: content(1), page, part };
    assert_eq!(pages.document(shelf.io(), &content(2))?, None);
    assert_eq!(pages.records(shelf.io(), &content(2))?, []);
    assert_eq!(pages.text(shelf.io(), &key(4, 0), unopened)?, Some(b"four".to_vec()));
    assert_eq!(
        (pages.text(shelf.io(), &key(3, 0), unopened)?, pages.text(shelf.io(), &key(4, 1), unopened)?),
        (None, None)
    );
    let empty = shelf.open(&[shelf.put(2, &PageRows::default())?])?;
    assert_eq!((empty.rows(), empty.document(shelf.io(), &content(1))?), (vec![0], None));
    assert_eq!(empty.records(shelf.io(), &content(1))?, []);
    Ok(())
}

#[test]
fn a_document_of_twenty_thousand_waiting_pages_is_one_short_row() -> Tested {
    let shelf = Shelf::new();
    let sizes = [1, 20_000].map(|last| {
        let mut rows = PageRows::default();
        rows.note(PagedDocument {
            waiting: vec![PageSpan { first: 1, last, cause: ReadingCause::Unseen }],
            ..paged(1)
        });
        shelf.put(u64::from(last), &rows).map(|layer| layer.imprint.length)
    });
    let [one, many] = sizes;
    assert_eq!(many? - one?, 2, "the last page of the span takes two bytes more");
    Ok(())
}

#[test]
fn a_fold_drops_the_rows_of_a_content_that_no_file_holds() -> Tested {
    let shelf = Shelf::new();
    let (mut lower, mut upper) = (PageRows::default(), PageRows::default());
    for number in 1..=3 {
        lower.note(paged(number));
        lower.keep(page_read(content(number), 1, PageEnd::Whole), b"one");
        upper.keep(page_read(content(number), 2, PageEnd::AtBound), b"two");
    }
    let named = [shelf.put(1, &lower)?, shelf.put(2, &upper)?];
    let folded = shelf.fold(&shelf.open(&named)?, 0, 3, &|held| *held != content(2))?;
    let pages = shelf.open(&[folded])?;
    let mut kept = lower;
    overlay(&mut kept, &upper);
    kept.documents.remove(&content(2));
    kept.pages.retain(|key, _| key.content != content(2));
    assert_eq!((shelf.rows(&pages)?, pages.rows()), (kept, vec![6]));
    Ok(())
}

#[test]
fn a_fold_writes_the_rows_of_the_layers_it_folds_and_of_no_older_one() -> Tested {
    let shelf = Shelf::new();
    let rows = [1, 2, 3].map(|number| {
        let mut rows = PageRows::default();
        rows.note(paged(number));
        rows.keep(page_read(content(number), 1, PageEnd::Whole), b"one");
        rows
    });
    let named = (1..).zip(&rows).map(|(id, rows)| shelf.put(id, rows)).collect::<Result<Vec<Layered>, Failure>>()?;
    let folded = shelf.fold(&shelf.open(&named)?, 1, 4, &|_| true)?;
    assert_eq!(shelf.open(&[folded])?.rows(), [4]);
    Ok(())
}

#[test]
fn the_row_of_the_least_content_and_the_least_page_are_walked_too() -> Tested {
    let shelf = Shelf::new();
    let least = ContentHash::default();
    let mut rows = PageRows::default();
    rows.note(PagedDocument { content: least, ..paged(1) });
    rows.keep(page_read(least, 0, PageEnd::Whole), b"none");
    let pages = shelf.open(&[shelf.put(1, &rows)?])?;
    assert_eq!(pages.records(shelf.io(), &least)?, [page_read(least, 0, PageEnd::Whole)]);
    let folded = shelf.fold(&pages, 0, 2, &|_| true)?;
    assert_eq!(shelf.open(&[folded])?.rows(), [2]);
    Ok(())
}

#[test]
fn a_fold_asks_once_for_each_content_whether_a_file_holds_it() -> Tested {
    let shelf = Shelf::new();
    let mut rows = PageRows::default();
    rows.note(paged(1));
    (1..=300).for_each(|page| rows.keep(page_read(content(1), page, PageEnd::Whole), b"text"));
    (1..=300).for_each(|page| rows.keep(page_read(content(2), page, PageEnd::Whole), b"text"));
    let pages = shelf.open(&[shelf.put(1, &rows)?])?;
    let mut asked = Vec::new();
    let mut writer = page_writer(&shelf.files, Path::new(FOLDER), 2, shelf.deadline)?;
    pages.fold(
        shelf.io(),
        0,
        &mut |content| {
            asked.push(*content);
            Ok(true)
        },
        &mut writer,
    )?;
    let mut of_the_pages = [content(1), content(2)];
    of_the_pages.sort_unstable();
    assert_eq!((asked.first(), asked.get(1..)), (Some(&content(1)), Some(&of_the_pages[..])));
    assert_eq!(writer.entered(), 601);
    Ok(())
}

#[test]
fn one_page_is_found_without_reading_the_others() -> Tested {
    let shelf = Shelf::new();
    let mut rows = PageRows::default();
    (0..200).for_each(|number| rows.note(paged(number)));
    (1..=5_000).for_each(|page| rows.keep(page_read(content(1), page, PageEnd::Whole), &[7; 1_000]));
    let pages = shelf.open(&[shelf.put(1, &rows)?])?;
    let before = bytes_read(&shelf.files.faults);
    pages.text(shelf.io(), &PageKey { content: content(1), page: 2_500, part: 0 }, unopened)?;
    let read = bytes_read(&shelf.files.faults) - before;
    assert!(read < 32 << 10, "one row, one text and the sieve: {read} bytes");
    assert!(largest_write(&shelf.files.faults) <= 64 << 10, "a layer is written in pieces");
    Ok(())
}

#[test]
fn a_kill_at_each_change_leaves_the_pages_before_or_after() -> Tested {
    let (folder, mut outcomes) = (Path::new(FOLDER), Vec::new());
    let (mut first, mut second) = (PageRows::default(), PageRows::default());
    first.note(paged(1));
    second.note(paged(2));
    second.keep(page_read(content(1), 1, PageEnd::Whole), b"one");
    let mut both = first.clone();
    overlay(&mut both, &second);
    for change in 0.. {
        let shelf = Shelf::new();
        let base = Manifest { number: 1, format: FORMAT, pages: vec![shelf.put(1, &first)?], ..Manifest::default() };
        publish(&shelf.files, folder, &base)?.settle()?;
        shelf.files.faults.crash_at(shelf.files.faults.changes() + change);
        let written = shelf.put(2, &second).and_then(|layer| {
            let named = [base.pages.clone(), vec![layer]].concat();
            publish(&shelf.files, folder, &Manifest { number: 2, pages: named, ..base.clone() })?.settle()
        });
        let shelf = Shelf { files: shelf.files.faults.restarted(), ..Shelf::new() };
        let found = newest(shelf.io(), folder)?;
        let rows = shelf.rows(&shelf.open(&found.pages)?)?;
        let expected = if found.number == 1 { &first } else { &both };
        assert_eq!(&rows, expected, "a kill at change {change}");
        outcomes.push(found.number);
        if written.is_ok() {
            break;
        }
    }
    assert!(outcomes.is_sorted() && outcomes.first() == Some(&1) && outcomes.last() == Some(&2), "{outcomes:?}");
    Ok(())
}

#[test]
fn a_damaged_layer_is_named_and_the_others_still_open() -> Tested {
    let shelf = Shelf::new();
    let (mut one, mut two) = (PageRows::default(), PageRows::default());
    one.note(paged(1));
    two.note(paged(2));
    let named = [shelf.put(1, &one)?, shelf.put(2, &two)?];
    let path = Path::new(FOLDER).join(pages_name(2));
    shelf.files.faults.damage(&path, 9);
    let failure = shelf.open(&named).err();
    assert!(matches!(&failure, Some(Failure::Damaged(at)) if *at == path), "{failure:?}");
    let [kept, _] = named;
    assert_eq!(shelf.rows(&shelf.open(&[kept])?)?, one);
    Ok(())
}
