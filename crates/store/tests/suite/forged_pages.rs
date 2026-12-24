use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::PageEnd;
use sift_core::time::{Clock, Deadline};
use sift_core::wire::Writer;
use sift_store::cache::Cache;
use sift_store::container::{Container, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{Layered, pages_name};
use sift_store::pages::{Pages, PictureText, pictured};
use sift_store::records::{PageOutcome, PageRecord, PagedDocument};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::pages::{PageRows, page_read, put_pages, unopened};
use sift_testkit::seeded::Seeded;

use crate::hostile::{damaged, hostile, mutated};
use crate::layering::{Tested, content};

const FOLDER: &str = "store";
const ROUNDS: u64 = 600;
const TAGS: [&str; 9] = [
    "counts",
    "documents",
    "document-blocks",
    "pages",
    "page-blocks",
    "texts",
    "contents",
    "pictures",
    "picture-blocks",
];
const EVERY: [u8; 8] = [u8::MAX; 8];

struct Tray {
    files: Memory,
    cache: Cache,
    deadline: Deadline,
}

impl Tray {
    fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
        Self { files: Memory::from(clock), cache: Cache::new(0), deadline }
    }

    fn io(&self) -> Io<'_> {
        Io { files: &self.files, cache: &self.cache, deadline: self.deadline }
    }

    fn opened(&self, bytes: &[u8]) -> Result<Pages, Failure> {
        let path = Path::new(FOLDER).join(pages_name(1));
        self.files.write(&path, bytes)?;
        let imprint = Container::open(self.io(), &path)?.imprint();
        Pages::open(self.io(), Path::new(FOLDER), &[Layered { id: 1, imprint }], &Pages::default())
    }
}

fn broken() -> Failure {
    Failure::Damaged(Path::new(FOLDER).join(pages_name(1)))
}

#[derive(Clone, Default)]
struct Forged {
    documents: Vec<u8>,
    document_blocks: Vec<u8>,
    pages: Vec<u8>,
    page_blocks: Vec<u8>,
    pictures: Vec<u8>,
    picture_blocks: Vec<u8>,
    after_counts: Vec<u8>,
}

fn written(parts: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut writer = Writer::default();
    parts(&mut writer);
    writer.finish()
}

impl Forged {
    fn bytes(&self) -> Vec<u8> {
        let counts = written(|writer| {
            writer.number(1);
            writer.number(1);
            writer.raw(&self.after_counts);
        });
        let Self { documents, document_blocks, pages, page_blocks, pictures, picture_blocks, .. } = self;
        let (text, every, none) = (b"text".to_vec(), EVERY.to_vec(), written(|writer| writer.number(0)));
        let blocks = if picture_blocks.is_empty() { &none } else { picture_blocks };
        let held = [&counts, documents, document_blocks, pages, page_blocks, &text, &every, pictures, blocks];
        packed(&TAGS.iter().zip(held).map(|(tag, bytes)| Tagged { tag, bytes }).collect::<Vec<Tagged<'_>>>()).bytes
    }

    fn document(rest: impl FnOnce(&mut Writer)) -> Self {
        let documents = written(|writer| {
            writer.raw(content(1).bytes());
            rest(writer);
        });
        Self { document_blocks: head(1, wide(documents.len())), documents, ..Self::default() }
    }

    fn page(rest: impl FnOnce(&mut Writer)) -> Self {
        let key = written(|writer| {
            writer.raw(content(1).bytes());
            writer.number(1);
            writer.number(0);
        });
        let pages = [key.clone(), written(rest)].concat();
        let page_blocks = [key, written(|writer| writer.number(wide(pages.len())))].concat();
        Self { pages, page_blocks, ..Self::default() }
    }
}

fn head(number: u64, length: u64) -> Vec<u8> {
    written(|writer| {
        writer.raw(content(number).bytes());
        writer.number(length);
    })
}

fn document_of(forged: &Forged) -> Result<Option<PagedDocument>, Failure> {
    let tray = Tray::new();
    tray.opened(&forged.bytes())?.document(tray.io(), &content(1))
}

fn records_of(forged: &Forged) -> Result<Vec<PageRecord>, Failure> {
    let tray = Tray::new();
    tray.opened(&forged.bytes())?.records(tray.io(), &content(1))
}

fn waiting(spans: &[[u64; 3]]) -> Forged {
    noted(spans, &[])
}

fn noted(spans: &[[u64; 3]], figures: &[[u64; 6]]) -> Forged {
    Forged::document(|writer| {
        (0..8).for_each(|_| writer.number(0));
        writer.text("");
        writer.number(wide(spans.len()));
        for [first, last, cause] in spans {
            writer.number(*first);
            writer.number(*last);
            writer.byte(u8::try_from(*cause).unwrap_or(u8::MAX));
        }
        writer.number(wide(figures.len()));
        for [page, part, edges @ ..] in figures {
            writer.number(*page);
            writer.number(*part);
            writer.raw(&edges.map(|edge| u8::try_from(edge).unwrap_or(u8::MAX)));
        }
    })
}

#[test]
fn figures_that_wait_ascend_and_name_a_page_a_part_and_an_area_or_are_damaged() -> Tested {
    let sound = [[1, 1, 0, 0, 9, 9], [1, 2, 0, 0, 128, 128], [2, 1, 5, 5, 6, 6]];
    let whole = document_of(&noted(&[[1, 3, 0]], &sound))?.ok_or("a row")?;
    assert_eq!(whole.figures.iter().map(|view| [view.page, view.part]).collect::<Vec<_>>(), [[1, 1], [1, 2], [2, 1]]);
    let forged = [
        &[[0, 1, 0, 0, 9, 9]][..],
        &[[1, 0, 0, 0, 9, 9]],
        &[[1, 1, 9, 0, 9, 9]],
        &[[1, 1, 0, 0, 9, 129]],
        &[[1, 2, 0, 0, 9, 9], [1, 1, 0, 0, 9, 9]],
        &[[2, 1, 0, 0, 9, 9], [1, 1, 0, 0, 9, 9]],
        &[[1, 1, 0, 0, 9, 9], [1, 1, 0, 0, 9, 9]],
        &[[u64::from(u32::MAX) + 1, 1, 0, 0, 9, 9]],
    ];
    for figures in forged {
        assert_eq!(document_of(&noted(&[], figures)), Err(broken()), "{figures:?}");
    }
    Ok(())
}

#[test]
fn spans_of_waiting_pages_ascend_name_a_page_and_a_known_cause_or_are_damaged() -> Tested {
    let whole = document_of(&waiting(&[[1, 3, 0], [4, 4, 1]]))?.ok_or("a row")?;
    assert_eq!(whole.waiting.iter().map(|span| [span.first, span.last]).collect::<Vec<[u32; 2]>>(), [[1, 3], [4, 4]]);
    let forged = [
        &[[0, 3, 0]][..],
        &[[3, 2, 0]],
        &[[1, 3, 0], [3, 4, 0]],
        &[[5, 6, 0], [1, 2, 0]],
        &[[1, 1, 9]],
        &[[1, u64::from(u32::MAX) + 1, 0]],
    ];
    for spans in forged {
        assert_eq!(document_of(&waiting(spans)), Err(broken()), "{spans:?}");
    }
    Ok(())
}

fn page(longest: u64, [task, outcome, end]: [u8; 3]) -> Forged {
    Forged::page(|writer| {
        writer.raw(ContentHash::of(b"model").bytes());
        writer.number(longest);
        writer.byte(task);
        writer.byte(outcome);
        writer.raw(ContentHash::of(b"picture").bytes());
        writer.byte(end);
        writer.number(0);
        writer.number(4);
    })
}

#[test]
fn a_page_read_by_an_unknown_task_to_an_unknown_end_or_at_an_impossible_length_is_damaged() -> Tested {
    let read = records_of(&page(1540, [0, 0, 0]))?;
    assert_eq!(
        read.iter().map(|record| (record.key.page, record.by.longest)).collect::<Vec<(u32, u16)>>(),
        [(1, 1540)]
    );
    let lies =
        [page(u64::from(u16::MAX) + 1, [0, 0, 0]), page(1540, [9, 0, 0]), page(1540, [0, 9, 0]), page(1540, [0, 0, 9])];
    for (number, forged) in (0..).zip(&lies) {
        assert_eq!(records_of(forged), Err(broken()), "{number}");
    }
    Ok(())
}

fn shown_at(shown: &[u8], block: u64) -> Forged {
    let pictures = written(|writer| {
        writer.raw(ContentHash::of(shown).bytes());
        writer.number(block);
    });
    let picture_blocks = written(|writer| {
        writer.number(1);
        writer.raw(ContentHash::of(shown).bytes());
        writer.number(0);
        writer.number(wide(pictures.len()));
    });
    Forged { pictures, picture_blocks, ..page(1540, [0, 0, 1]) }
}

#[test]
fn a_picture_said_to_lie_where_no_page_shows_it_is_damaged() {
    let text_of = |forged: &Forged, shown: &[u8]| {
        let tray = Tray::new();
        pictured(&tray.opened(&forged.bytes())?, tray.io(), &ContentHash::of(shown))
    };
    let text = PictureText { end: PageEnd::AtBound, packed: b"text".to_vec() };
    assert_eq!(text_of(&shown_at(b"picture", 0), b"picture"), Ok(Some(text)));
    assert_eq!(text_of(&shown_at(b"picture", 0), b"another"), Ok(None));
    assert_eq!(text_of(&shown_at(b"another", 0), b"another"), Err(broken()));
    for block in [1, u64::MAX] {
        assert_eq!(text_of(&shown_at(b"picture", block), b"picture"), Err(broken()), "{block}");
    }
}

#[test]
fn blocks_that_do_not_cover_their_rows_in_ascending_order_are_damaged_when_the_layer_is_opened() -> Tested {
    let whole = waiting(&[]);
    let length = wide(whole.documents.len());
    let (low, high) = if content(1) < content(2) { (1, 2) } else { (2, 1) };
    let pair = |first, second| [head(first, length), head(second, length)].concat();
    let lies = [
        (whole.documents.clone(), head(1, length.saturating_add(1))),
        (whole.documents.clone(), head(1, 1)),
        (whole.documents.clone(), Vec::new()),
        (whole.documents.clone(), head(1, length).split_last().map_or_else(Vec::new, |(_, cut)| cut.to_vec())),
        (whole.documents.repeat(2), pair(high, low)),
        (whole.documents.repeat(2), pair(low, low)),
        (whole.documents.repeat(2), [head(low, u64::MAX), head(high, 1)].concat()),
    ];
    let opened = |documents, document_blocks| {
        let forged = Forged { documents, document_blocks, ..Forged::default() };
        Tray::new().opened(&forged.bytes()).map(|pages| pages.rows())
    };
    for (number, (documents, blocks)) in (0..).zip(lies) {
        assert_eq!(opened(documents, blocks), Err(broken()), "{number}");
    }
    assert_eq!(opened(whole.documents.repeat(2), pair(low, high))?, [2]);
    Ok(())
}

#[test]
fn bytes_after_the_counts_of_a_layer_are_damage() -> Tested {
    let whole = waiting(&[]);
    assert_eq!(Tray::new().opened(&whole.bytes())?.rows(), [2]);
    let longer = Forged { after_counts: vec![0], ..whole };
    assert_eq!(Tray::new().opened(&longer.bytes()).map(|pages| pages.rows()), Err(broken()));
    Ok(())
}

fn row_of(number: u64) -> Vec<u8> {
    written(|writer| {
        writer.raw(content(number).bytes());
        (0..8).for_each(|_| writer.number(0));
        writer.text("");
        writer.number(0);
        writer.number(0);
    })
}

#[test]
fn rows_of_a_block_ascend_from_the_key_its_head_names_or_are_damaged() -> Tested {
    let (low, high) = if content(1) < content(2) { (1, 2) } else { (2, 1) };
    let walked = |named: u64, held: &[u64]| {
        let documents: Vec<u8> = held.iter().flat_map(|number| row_of(*number)).collect();
        let document_blocks = head(named, wide(documents.len()));
        let (tray, mut seen) = (Tray::new(), Vec::new());
        let pages = tray.opened(&Forged { documents, document_blocks, ..Forged::default() }.bytes())?;
        pages.documents(tray.io(), &mut |document| {
            seen.push(document.content);
            Ok(true)
        })?;
        Ok::<Vec<ContentHash>, Failure>(seen)
    };
    assert_eq!(walked(low, &[low, high])?, [content(low), content(high)]);
    for (named, held) in [(low, &[high][..]), (high, &[high, low]), (low, &[low, low]), (low, &[low, high, high])] {
        assert_eq!(walked(named, held), Err(broken()), "{named}: {held:?}");
    }
    Ok(())
}

fn rows() -> PageRows {
    let mut rows = PageRows::default();
    for number in 0..40 {
        rows.note(PagedDocument { content: content(number), pages: number, without: 1, ..PagedDocument::default() });
        for page in 1..4 {
            rows.keep(page_read(content(number), page, PageEnd::Whole), &[b'x'; 300]);
        }
    }
    rows
}

fn observed(bytes: &[u8]) -> Result<PageRows, Failure> {
    let tray = Tray::new();
    let (pages, mut seen) = (tray.opened(bytes)?, PageRows::default());
    pages.documents(tray.io(), &mut |document| {
        seen.note(document);
        Ok(true)
    })?;
    for number in 0..42 {
        if let Some(document) = pages.document(tray.io(), &content(number))? {
            seen.note(document);
        }
        for record in pages.records(tray.io(), &content(number))? {
            let text = pages.text(tray.io(), &record.key, unopened)?.unwrap_or_default();
            if let PageOutcome::Read { picture, .. } = &record.outcome {
                pictured(&pages, tray.io(), picture)?;
            }
            seen.keep(record, &text);
        }
    }
    Ok(seen)
}

struct Layer {
    pristine: Vec<u8>,
    sections: Vec<Vec<u8>>,
}

fn layer() -> Result<Layer, Failure> {
    let tray = Tray::new();
    put_pages(&tray.files, Path::new(FOLDER), 1, &rows(), tray.deadline)?;
    let path = Path::new(FOLDER).join(pages_name(1));
    let pristine = tray.files.read(&path, 0, tray.files.length(&path)?, tray.deadline)?;
    let container = Container::open(tray.io(), &path)?;
    let sections = TAGS.iter().map(|tag| container.whole(tray.io(), tag)).collect::<Result<_, _>>()?;
    Ok(Layer { pristine, sections })
}

#[test]
fn hostile_page_layers_are_refused_as_damaged() -> Tested {
    let mut random = Seeded::new(0x5107_0586);
    let Layer { pristine, .. } = layer()?;
    let expected = observed(&pristine)?;
    assert_eq!(expected, rows());
    let unrefused = |_: &u64| !damaged(&observed(&hostile(&mut random, &pristine)), &expected);
    assert_eq!((0..ROUNDS).filter(unrefused).collect::<Vec<_>>(), Vec::<u64>::new());
    Ok(())
}

#[test]
fn page_layers_of_forged_sections_are_read_or_refused_as_damaged() -> Tested {
    let mut random = Seeded::new(0x5107_0587);
    let Layer { sections, .. } = layer()?;
    let mut violations = Vec::new();
    for round in 0..ROUNDS {
        let changed: Vec<Vec<u8>> = sections
            .iter()
            .map(|section| if random.below(4) == 0 { mutated(&mut random, section) } else { section.clone() })
            .collect();
        let forged: Vec<Tagged<'_>> = TAGS.iter().zip(&changed).map(|(tag, bytes)| Tagged { tag, bytes }).collect();
        if !matches!(observed(&packed(&forged).bytes), Ok(_) | Err(Failure::Damaged(_))) {
            violations.push(round);
        }
    }
    assert_eq!(violations, Vec::<u64>::new());
    Ok(())
}
