use std::collections::{BTreeMap, BTreeSet};

use sift_core::hash::ContentHash;
use sift_core::page::{PageEnd, ReadingCause};
use sift_store::pages::{Pages, PictureText, pictured, shortest};
use sift_store::records::{PageOutcome, PageRecord, PageSpan, PagedDocument};
use sift_testkit::memory::bytes_read;
use sift_testkit::pages::{PageRows, page_read};
use sift_testkit::seeded::Seeded;

use crate::layering::{Tested, content};
use crate::page_layers::{CONTENTS, Shelf, random_rows};

type Found<T> = Result<T, Box<dyn std::error::Error>>;

fn picture(number: u64) -> ContentHash {
    ContentHash::of(format!("picture {number}").as_bytes())
}

fn shows(number: u64, page: u32, shown: u64) -> PageRecord {
    let end = PageEnd::AtBound;
    PageRecord { outcome: PageOutcome::Read { picture: picture(shown), end }, ..page_read(content(number), page, end) }
}

fn text(packed: &[u8]) -> PictureText {
    PictureText { end: PageEnd::AtBound, packed: packed.to_vec() }
}

fn found(shelf: &Shelf, pages: &Pages, number: u64) -> Found<Option<PictureText>> {
    Ok(pictured(pages, shelf.io(), &picture(number))?)
}

#[test]
fn the_text_of_a_picture_is_found_in_whatever_layer_it_was_read_and_after_a_fold() -> Tested {
    let (shelf, mut one, mut two) = (Shelf::new(), PageRows::default(), PageRows::default());
    one.keep(shows(1, 1, 7), b"marl");
    one.keep(shows(1, 2, 8), b"loess");
    two.keep(shows(2, 1, 9), b"tufa");
    let refused = PageOutcome::Refused { reason: "is no picture".to_owned() };
    two.keep(PageRecord { outcome: refused, ..shows(2, 2, 10) }, b"");
    let named = [shelf.put(1, &one)?, shelf.put(2, &two)?];
    let pages = shelf.open(&named)?;
    let both = shelf.open(&[shelf.fold(&pages, 0, 3, &|_| true)?])?;
    let second = shelf.open(&[shelf.fold(&pages, 0, 4, &|held| *held == content(2))?])?;
    for (opened, kept) in [(&pages, true), (&both, true), (&second, false)] {
        assert_eq!(found(&shelf, opened, 7)?, kept.then(|| text(b"marl")));
        assert_eq!(found(&shelf, opened, 8)?, kept.then(|| text(b"loess")));
        assert_eq!((found(&shelf, opened, 9)?, found(&shelf, opened, 10)?), (Some(text(b"tufa")), None));
    }
    let empty = shelf.open(&[shelf.put(5, &PageRows::default())?])?;
    assert_eq!(found(&shelf, &empty, 7)?, None);
    Ok(())
}

#[test]
fn the_newest_reading_of_a_picture_is_the_one_that_is_found() -> Tested {
    let (shelf, mut one, mut two) = (Shelf::new(), PageRows::default(), PageRows::default());
    one.keep(shows(1, 1, 7), b"an older reading");
    two.keep(shows(2, 1, 7), b"a newer reading");
    let pages = shelf.open(&[shelf.put(1, &one)?, shelf.put(2, &two)?])?;
    assert_eq!(found(&shelf, &pages, 7)?, Some(text(b"a newer reading")));
    Ok(())
}

#[test]
fn a_picture_on_five_thousand_pages_is_found_without_reading_them_all() -> Tested {
    let (shelf, mut rows) = (Shelf::new(), PageRows::default());
    (1..=5_000).for_each(|page| rows.keep(shows(1, page, 7), b"a logo"));
    (1..=5_000).for_each(|page| rows.keep(shows(2, page, u64::from(page) + 100), b"a page"));
    let pages = shelf.open(&[shelf.put(1, &rows)?])?;
    for (number, expected) in [(7, Some(text(b"a logo"))), (2_600, Some(text(b"a page"))), (99, None)] {
        let before = bytes_read(&shelf.files.faults);
        assert_eq!(found(&shelf, &pages, number)?, expected, "{number}");
        let read = bytes_read(&shelf.files.faults) - before;
        assert!(read <= 148 << 10, "two blocks of hashes, some rows and one text: {read} bytes");
    }
    Ok(())
}

type Texts = BTreeMap<ContentHash, BTreeSet<Vec<u8>>>;

fn enter(texts: &mut Texts, rows: &PageRows) {
    for page in rows.pages.values() {
        if let PageOutcome::Read { picture, .. } = &page.record.outcome {
            texts.entry(*picture).or_default().insert(page.packed.clone());
        }
    }
}

#[test]
fn any_order_of_writes_and_folds_finds_a_text_for_every_picture_that_a_page_shows() -> Tested {
    let mut seeded = Seeded::new(587);
    for round in 0..3 {
        let (shelf, mut named, mut written) = (Shelf::new(), Vec::new(), Texts::new());
        for id in 1..=12 {
            let pages = shelf.open(&named)?;
            if let Some(from) = pages.due() {
                let layer = shelf.fold(&pages, from, id, &|_| true)?;
                named.truncate(from);
                named.push(layer);
            } else {
                let rows = random_rows(&mut seeded);
                enter(&mut written, &rows);
                named.push(shelf.put(id, &rows)?);
            }
        }
        let (pages, mut shown) = (shelf.open(&named)?, Texts::new());
        enter(&mut shown, &shelf.rows(&pages)?);
        assert!(shown.len() > 20, "round {round}: {} pictures", shown.len());
        for picture in shown.keys() {
            let text = pictured(&pages, shelf.io(), picture)?.ok_or("a picture that a page shows")?;
            let known = written.get(picture).is_some_and(|texts| texts.contains(&text.packed));
            assert!(known, "round {round}: a text of another picture");
        }
    }
    Ok(())
}

fn awaiting(number: u64, last: u32) -> PagedDocument {
    let waiting = vec![PageSpan { first: 1, last, cause: ReadingCause::Unseen }];
    PagedDocument { content: content(number), waiting, ..PagedDocument::default() }
}

fn picked(shelf: &Shelf, pages: &Pages, most: usize, passed: &[u64]) -> Found<Vec<u64>> {
    let passed: Vec<ContentHash> = passed.iter().map(|number| content(*number)).collect();
    let first = shortest(pages, shelf.io(), most, &|held| passed.contains(held))?;
    let numbered = |document: &PagedDocument| (0..CONTENTS).find(|number| content(*number) == document.content);
    Ok(first.iter().filter_map(numbered).collect())
}

#[test]
fn the_documents_with_the_fewest_waiting_pages_come_first_and_the_newer_among_equals() -> Tested {
    let shelf = Shelf::new();
    let mut layers = Vec::new();
    for (id, documents) in
        [(1, [(1, 4), (2, 1), (3, 9)]), (2, [(4, 2), (5, 300), (1, 2)]), (3, [(6, 1), (7, 5), (8, 2)])]
    {
        let mut rows = PageRows::default();
        for (number, last) in documents {
            rows.note(awaiting(number, last));
        }
        rows.note(PagedDocument { content: content(9), read: 4, ..PagedDocument::default() });
        layers.push(shelf.put(id, &rows)?);
    }
    let pages = shelf.open(&layers)?;
    let two = if content(1) < content(4) { [1, 4] } else { [4, 1] };
    let every = [&[6, 2, 8], &two[..], &[7, 3, 5]].concat();
    assert_eq!(picked(&shelf, &pages, 99, &[])?, every);
    assert_eq!(picked(&shelf, &pages, 3, &[])?, [6, 2, 8]);
    assert_eq!(picked(&shelf, &pages, 3, &[6, 8, 1, 4])?, [2, 7, 3]);
    assert_eq!(picked(&shelf, &pages, 0, &[])?, [0; 0]);
    Ok(())
}
