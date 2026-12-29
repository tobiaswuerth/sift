use std::collections::BTreeMap;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::page::PageEnd;
use sift_store::catalog::State;
use sift_store::container::{Container, FINE};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::hold_changes::HoldChanges;
use sift_store::holds::Holds;
use sift_store::layer_writing::LayerWriting;
use sift_store::manifest::{Layered, pages_name};
use sift_store::pages::{PageNeeds, Pages, readings_of};
use sift_store::readings::{PictureAsked, PictureReading, ReadingKey, ReadingOutcome, ReadingStep};
use sift_store::records::{PageOutcome, PageRecord, PagedDocument};
use sift_testkit::memory::bytes_read;
use sift_testkit::pages::{PageRows, asked, page_layer, page_read, page_writer, read_step};
use sift_testkit::seeded::Seeded;

use crate::layering::{Tested, content};
use crate::page_layers::{FOLDER, Shelf};
use crate::rack::{Rack, described, picture, row};

const STEPS: [ReadingStep; 4] =
    [ReadingStep::Outline, ReadingStep::Region(0), ReadingStep::Region(300), ReadingStep::Picture(1)];

pub(crate) fn folded_with(
    shelf: &Shelf,
    pages: &Pages,
    from: usize,
    id: u64,
    needs: &mut PageNeeds<'_>,
) -> Result<Layered, Failure> {
    let mut writer = page_writer(&shelf.files, FOLDER.as_ref(), id, shelf.deadline)?;
    pages.fold(shelf.io(), from, needs, &mut writer)?;
    page_layer(&shelf.files, FOLDER.as_ref(), id, writer.finish()?)
}

fn shows(document: u64, page: u32, shown: u64) -> PageRecord {
    let outcome = PageOutcome::Read { picture: picture(shown), end: PageEnd::Whole };
    PageRecord { outcome, ..page_read(content(document), page, PageEnd::Whole) }
}

fn outline_of(number: u64, packed: &[u8]) -> PictureReading {
    read_step(asked(picture(number)), ReadingStep::Outline, packed)
}

fn found(pages: &Pages, io: Io<'_>, numbers: impl IntoIterator<Item = u64>) -> Result<Vec<u64>, Failure> {
    let mut found = Vec::new();
    for number in numbers {
        found.extend((!readings_of(pages, io, &asked(picture(number)))?.is_empty()).then_some(number));
    }
    Ok(found)
}

#[test]
fn what_was_read_of_a_picture_is_found_by_the_picture_and_its_readers_in_the_order_of_the_steps() -> Tested {
    let (shelf, mut lower, mut upper) = (Shelf::new(), PageRows::default(), PageRows::default());
    let wanted = asked(picture(1));
    let others = [asked(picture(2)), PictureAsked { readers: ContentHash::of(b"other readers"), ..wanted }];
    for step in STEPS {
        for other in others {
            lower.read(read_step(other, step, b"of another picture or readers"));
        }
    }
    let refused = ReadingOutcome::Refused { reason: "endet immer im Kreis".to_owned() };
    let cut = ReadingOutcome::Read { end: PageEnd::AtBound };
    let steps = [
        read_step(wanted, ReadingStep::Outline, b"two regions"),
        read_step(wanted, ReadingStep::Region(0), b"marl"),
        PictureReading { outcome: cut, ..read_step(wanted, ReadingStep::Region(300), b"loess") },
        PictureReading { outcome: refused, ..read_step(wanted, ReadingStep::Picture(1), b"") },
    ];
    let [outline, first, second, pictured] = steps.clone();
    lower.read(first);
    lower.read(outline);
    upper.read(pictured);
    upper.read(second);
    let pages = shelf.open(&[shelf.put(1, &lower)?, shelf.put(2, &upper)?])?;
    assert_eq!(readings_of(&pages, shelf.io(), &wanted)?, steps);
    for other in &others {
        assert_eq!(readings_of(&pages, shelf.io(), other)?.len(), STEPS.len(), "{other:?}");
    }
    assert_eq!(readings_of(&pages, shelf.io(), &asked(picture(3)))?, []);
    Ok(())
}

#[test]
fn a_step_that_was_read_again_is_found_as_it_was_read_last() -> Tested {
    let (shelf, mut lower, mut upper) = (Shelf::new(), PageRows::default(), PageRows::default());
    lower.read(outline_of(1, b"older"));
    upper.read(outline_of(1, b"newer"));
    let pages = shelf.open(&[shelf.put(1, &lower)?, shelf.put(2, &upper)?])?;
    assert_eq!(readings_of(&pages, shelf.io(), &asked(picture(1)))?, [outline_of(1, b"newer")]);
    Ok(())
}

#[test]
fn a_lost_page_layer_costs_what_it_held_and_nothing_else() -> Tested {
    let (shelf, mut lower, mut upper) = (Shelf::new(), PageRows::default(), PageRows::default());
    lower.read(outline_of(1, b"lower"));
    upper.read(outline_of(2, b"upper"));
    let pages = shelf.open(&[shelf.put(1, &lower)?, shelf.put(2, &upper)?])?;
    let left = |lost| found(&pages.without(lost), shelf.io(), 1..=2);
    assert_eq!((left(1)?, left(2)?, left(3)?), (vec![2], vec![1], vec![1, 2]));
    Ok(())
}

#[test]
fn a_page_layer_that_is_not_the_one_the_manifest_names_is_refused_by_the_name_of_its_file() -> Tested {
    let (shelf, mut one, mut two) = (Shelf::new(), PageRows::default(), PageRows::default());
    one.read(outline_of(1, b"one"));
    two.read(outline_of(2, b"another one"));
    let named = [shelf.put(1, &one)?, shelf.put(2, &two)?];
    let mistaken = shelf.open(&named.map(|layer| Layered { id: 1, ..layer })).err();
    assert_eq!(mistaken, Some(Failure::Damaged(Path::new(FOLDER).join(pages_name(1)))));
    Ok(())
}

#[test]
fn readings_that_do_not_ascend_are_refused_as_they_are_written() -> Tested {
    let shelf = Shelf::new();
    for (id, second) in [(1, ReadingStep::Outline), (2, ReadingStep::Region(0))] {
        let mut writer = page_writer(&shelf.files, FOLDER.as_ref(), id, shelf.deadline)?;
        writer.keep_reading(&read_step(asked(picture(1)), ReadingStep::Region(0), b"first"))?;
        let refused = writer.keep_reading(&read_step(asked(picture(1)), second, b"second"));
        assert!(matches!(&refused, Err(Failure::Refused { reason, .. }) if reason.contains("order")), "{refused:?}");
    }
    Ok(())
}

#[test]
fn a_fold_keeps_what_was_read_of_a_picture_while_a_live_document_shows_it_or_a_held_one_lists_it() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 8), (2, 9)], &[described(8, &[4, 5]), described(9, &[6])])?;
    let held = rack.holds()?;
    rack.hold(&[], &[described(9, &[7])])?;
    rack.enter(&HoldChanges::default(), &[row(1, State::Gone)])?;
    let released = rack.holds()?;
    let shelf = &rack.shelf;
    let (mut lower, mut upper) = (PageRows::default(), PageRows::default());
    lower.keep(shows(1, 1, 1));
    lower.keep(shows(1, 2, 2));
    lower.keep(shows(2, 1, 3));
    (1..=8).for_each(|number| upper.read(outline_of(number, b"regions")));
    let named = [shelf.put(1, &lower)?, shelf.put(2, &upper)?];
    let pages = shelf.open(&named)?;
    let kept = |holds: &Holds, from: usize, id: u64| {
        let carried = &mut |document: &ContentHash| Ok(*document == content(1));
        let folded = folded_with(shelf, &pages, from, id, &mut PageNeeds { carried, holds })?;
        let above: Vec<_> = named.iter().take(from).copied().chain([folded]).collect();
        found(&shelf.open(&above)?, shelf.io(), 1..=8)
    };
    assert_eq!(kept(&Holds::default(), 0, 3)?, [1, 2]);
    assert_eq!(kept(&Holds::default(), 1, 4)?, [1, 2], "the page that shows them lies in a layer that is not folded");
    assert_eq!(kept(&held, 0, 5)?, [1, 2, 4, 5, 6]);
    assert_eq!(kept(&released, 0, 6)?, [1, 2, 7], "neither a released document nor an older description lists any");
    Ok(())
}

#[test]
fn a_picture_that_was_refused_keeps_its_refusal_while_a_live_document_shows_it() -> Tested {
    let (shelf, mut rows) = (Shelf::new(), PageRows::default());
    let reason = "ended the readers three times".to_owned();
    let page = page_read(content(1), 1, PageEnd::Whole);
    let refused = PageOutcome::Refused { picture: Some(picture(1)), reason: reason.clone() };
    rows.keep(PageRecord { outcome: refused.clone(), ..page });
    let undrawn = PageOutcome::Refused { picture: None, reason: "is torn".to_owned() };
    rows.keep(PageRecord { outcome: undrawn.clone(), ..page_read(content(1), 2, PageEnd::Whole) });
    rows.read(PictureReading { outcome: ReadingOutcome::Refused { reason }, ..outline_of(1, b"") });
    let pages = shelf.open(&[shelf.put(1, &rows)?])?;
    let folded = shelf.open(&[shelf.fold(&pages, 0, 2, &|_| true)?])?;
    let outcomes: Vec<PageOutcome> =
        folded.records(shelf.io(), &content(1))?.into_iter().map(|record| record.outcome).collect();
    assert_eq!(outcomes, [refused, undrawn]);
    assert_eq!(found(&folded, shelf.io(), 1..=2)?, [1]);
    Ok(())
}

#[test]
fn a_fold_asks_once_for_all_steps_of_a_picture_whether_it_is_shown() -> Tested {
    let (shelf, mut rows) = (Shelf::new(), PageRows::default());
    rows.keep(shows(1, 1, 1));
    (0..500).for_each(|region| rows.read(read_step(asked(picture(1)), ReadingStep::Region(region), &[7; 200])));
    rows.read(outline_of(2, b"nobody shows it"));
    let pages = shelf.open(&[shelf.put(1, &rows)?])?;
    let mut contents = Vec::new();
    let mut writer = page_writer(&shelf.files, FOLDER.as_ref(), 2, shelf.deadline)?;
    let carried = &mut |content: &ContentHash| {
        contents.push(*content);
        Ok(true)
    };
    pages.fold(shelf.io(), 0, &mut PageNeeds { carried, holds: &Holds::default() }, &mut writer)?;
    assert_eq!((writer.entered(), contents), (501, vec![content(1); 2]), "once for the page, once for its picture");
    Ok(())
}

#[test]
fn what_was_read_of_one_picture_is_found_without_reading_the_others() -> Tested {
    let (shelf, mut rows) = (Shelf::new(), PageRows::default());
    (0..2_000).for_each(|number| rows.read(outline_of(number, &[7; 1_000])));
    let pages = shelf.open(&[shelf.put(1, &rows)?])?;
    let before = bytes_read(&shelf.files.faults);
    assert_eq!(readings_of(&pages, shelf.io(), &asked(picture(900)))?.len(), 1);
    let read = bytes_read(&shelf.files.faults) - before;
    assert!(read < 32 << 10, "the sieve, two blocks of rows and one text: {read} bytes");
    Ok(())
}

#[test]
fn rows_lie_in_blocks_of_four_kibibytes_and_each_block_names_its_first_key_once() -> Tested {
    let (shelf, mut rows) = (Shelf::new(), PageRows::default());
    (0..2_000).for_each(|number| rows.read(outline_of(number, b"a text")));
    shelf.put(1, &rows)?;
    let layer = Container::open(shelf.io(), &Path::new(FOLDER).join(pages_name(1)))?;
    let (held, heads) = (layer.length("readings"), layer.length("reading-blocks"));
    let blocks = heads / 67;
    assert!((held / (5 << 10)..=held / FINE + 1).contains(&blocks), "{blocks} blocks for {held} bytes of rows");
    Ok(())
}

#[test]
fn a_block_of_rows_ends_with_the_row_that_fills_it_to_the_last_byte() -> Tested {
    let sections = |length: usize, second: bool| {
        let (shelf, mut rows) = (Shelf::new(), PageRows::default());
        let outcome = ReadingOutcome::Refused { reason: "x".repeat(length) };
        rows.read(PictureReading { outcome, ..read_step(asked(picture(1)), ReadingStep::Outline, b"") });
        if second {
            rows.read(read_step(asked(picture(1)), ReadingStep::Region(1), b""));
        }
        shelf.put(1, &rows)?;
        let layer = Container::open(shelf.io(), &Path::new(FOLDER).join(pages_name(1)))?;
        Ok::<[u64; 2], Failure>([layer.length("readings"), layer.length("reading-blocks")])
    };
    let mut blocks = Vec::new();
    for length in 4_000..4_060 {
        let ([row, one], [_, both]) = (sections(length, false)?, sections(length, true)?);
        blocks.extend((FINE - 1..=FINE + 1).contains(&row).then_some((row, both > one + 1)));
    }
    assert_eq!(blocks, [(FINE - 1, false), (FINE, true), (FINE + 1, true)]);
    Ok(())
}

fn random_reading(seeded: &mut Seeded) -> PictureReading {
    let step = match (seeded.below(3), u32::try_from(seeded.below(1 << 32)).unwrap_or(0)) {
        (0, _) => ReadingStep::Outline,
        (1, number) => ReadingStep::Region(number),
        (_, number) => ReadingStep::Picture(number),
    };
    let outcome = match seeded.below(4) {
        0 => ReadingOutcome::Refused { reason: seeded.words(3) },
        1 => ReadingOutcome::Read { end: PageEnd::InLoop },
        _ => ReadingOutcome::Read { end: PageEnd::Whole },
    };
    let length = usize::try_from(seeded.below(500)).unwrap_or(0);
    let key = ReadingKey { asked: asked(picture(seeded.below(30))), step };
    PictureReading { key, outcome, packed: seeded.bytes(length) }
}

#[test]
fn any_order_of_readings_and_folds_gives_the_readings_of_a_plain_map() -> Tested {
    let mut seeded = Seeded::new(735);
    let (shelf, mut model, mut named) = (Shelf::new(), BTreeMap::new(), Vec::new());
    let mut shown = PageRows::default();
    (0..30).for_each(|number| shown.keep(shows(1, u32::try_from(number).unwrap_or(0) + 1, number)));
    shown.note(PagedDocument { content: content(1), ..PagedDocument::default() });
    named.push(shelf.put(1, &shown)?);
    for id in 2..=30 {
        let pages = shelf.open(&named)?;
        if let Some(from) = pages.due() {
            let folded = shelf.fold(&pages, from, id, &|_| true)?;
            named.truncate(from);
            named.push(folded);
        } else {
            let mut rows = PageRows::default();
            (0..seeded.below(60)).for_each(|_| rows.read(random_reading(&mut seeded)));
            model.extend(rows.readings.clone());
            named.push(shelf.put(id, &rows)?);
        }
        let (reopened, mut all) = (shelf.open(&named)?, BTreeMap::new());
        for number in 0..30 {
            let readings = readings_of(&reopened, shelf.io(), &asked(picture(number)))?;
            all.extend(readings.into_iter().map(|reading| (reading.key, reading)));
        }
        assert_eq!(all, model, "step {id}");
    }
    Ok(())
}
