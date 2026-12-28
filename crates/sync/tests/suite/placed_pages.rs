use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::page::{PageEnd, PageView};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_encode::Encoder;
use sift_index::frames::squeezed;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};
use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, Segment, pages_name};
use sift_store::records::{PageDrawing, PageKey, PageOutcome, PageRecord};
use sift_store::totals::PageSum;
use sift_testkit::converter::nest;
use sift_testkit::drawer::DrawLot;
use sift_testkit::encoder::Fake;
use sift_testkit::kit::encoded_sync;
use sift_testkit::pages::{PageRows, page_read, put_pages};
use sift_testkit::reader::{PageLot, page_name, whole};

use crate::nested::{Tested, inner, outer};
use crate::paged::{assert_pages_add_up, packed, row, scan};
use crate::reading_rig::{ReadingRig, Titling, reading_rig};

const NONE: PageSum = PageSum { documents: 0, pages: 0 };
const ROOM: usize = 1 << 14;
const EVERY: Duration = Duration::from_secs(60);

fn read_in(rig: &ReadingRig) -> PageSum {
    rig.kit.collection.snapshot().manifest().totals.to_place
}

fn text(rig: &ReadingRig, path: &str) -> Tested<String> {
    Ok(rig.kit.read(&format!("kit/{path}"), 1 << 20)?.text)
}

fn texts(name: &str, pages: u32) -> String {
    let every: Vec<String> = (1..=pages).map(|number| format!("~ {name} text {number}")).collect();
    format!("cover of {name}\n\n{}", every.join("\n\n"))
}

fn piece(text: &str) -> Piece {
    Piece { kind: Kind::Paragraph, text: text.to_owned(), place: None, marked: false }
}

fn lay(rig: &ReadingRig, path: &str, texts: Vec<Vec<u8>>) -> Tested {
    lay_parts(rig, path, (1..).map(PageView::whole).zip(texts).collect())
}

pub(crate) fn lay_parts(rig: &ReadingRig, path: &str, texts: Vec<(PageView, Vec<u8>)>) -> Tested {
    let (document, mut rows, mut records) = (row(&rig.kit, path)?, PageRows::default(), Vec::new());
    for (PageView { page, part, area }, packed) in texts {
        let read = page_read(document.content, page, PageEnd::Whole);
        let drawing = PageDrawing { area, ..read.drawing };
        let picture = ContentHash::of(format!("{page} {part}").as_bytes());
        let outcome = PageOutcome::Read { picture, end: PageEnd::Whole };
        let record = PageRecord { key: PageKey { part, ..read.key }, drawing, outcome, ..read };
        rows.keep(record.clone(), &packed);
        records.push(record);
    }
    let now = rig.kit.collection.snapshot().manifest().clone();
    let further = document.clone().advanced(&records);
    let totals = now.totals.minus(document.totals(), 1).plus(further.totals(), 1);
    rows.note(further);
    let (io, id) = (rig.kit.collection.working(), rig.kit.collection.fresh());
    let layer = put_pages(rig.kit.files.as_ref(), rig.kit.collection.folder(), id, &rows, io.deadline)?;
    let pages = now.pages.iter().copied().chain([layer]).collect();
    rig.kit.collection.turn().publish(Manifest { pages, totals, ..now })?;
    Ok(())
}

#[test]
fn what_was_read_of_a_scan_is_found_at_its_page_with_the_mark_after_the_next_sync() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 7)?;
    let tides = Titling { label: "doc_title", title: "Tides", body: "the estuary at dusk" };
    rig.line.headed(&page_name("a.aa", 7), &tides);
    rig.kit.sync()?;
    rig.read()?;
    assert_eq!((rig.kit.found("estuary")?, read_in(&rig)), (Vec::new(), PageSum { documents: 1, pages: 7 }));
    let report = rig.kit.sync()?;
    assert_eq!((report.failures, read_in(&rig)), (0, NONE));
    let hit = rig.kit.search("estuary", ROOM)?.hits.into_iter().next().ok_or("a hit")?;
    let told = (hit.at.as_str(), hit.under.as_str(), hit.text.as_str(), hit.marked);
    assert_eq!(told, ("kit/a.aa:15-17", "p7 > Tides", "Tides\n\nthe estuary at dusk", true));
    assert_pages_add_up(&rig.kit, "after the placing")
}

#[test]
fn two_pages_of_one_scan_that_look_alike_both_get_their_text() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 2, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
    rig.kit.sync()?;
    assert_eq!((rig.read()?.read, rig.asked().len()), (2, 1));
    rig.kit.sync()?;
    assert_eq!(text(&rig, "a.aa")?, "cover of a.aa\n\n~ a.aa text 1\n\n~ a.aa text 1");
    Ok(())
}

#[test]
fn a_file_whose_pages_stand_in_its_text_is_not_converted_again() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 3)?;
    rig.scanned("b.aa", 1)?;
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    let converted = rig.converter.calls().len();
    assert_eq!((converted, text(&rig, "a.aa")?, text(&rig, "b.aa")?), (4, texts("a.aa", 3), texts("b.aa", 1)));
    assert_eq!(rig.kit.sync()?.unchanged, 2);
    assert_eq!((rig.converter.calls().len(), rig.asked().len()), (4, 4));
    Ok(())
}

#[test]
fn a_document_inside_another_takes_in_its_pages_and_its_neighbours_stay_as_they_are() -> Tested {
    let rig = reading_rig(4)?;
    let within = vec![outer("granite cover"), scan(inner("one.md", "basalt"), 2, &[1, 2]), inner("two.md", "marl")];
    nest(&rig.converter, "pack.aa", within);
    rig.kit.tree.put("pack.aa", "the bytes of the pack");
    rig.readable("pack.aa#one.md", 2)?;
    rig.kit.sync()?;
    rig.read()?;
    let report = rig.kit.sync()?;
    assert_eq!((report.failures, report.unchanged, read_in(&rig)), (0, 3, NONE));
    assert_eq!(text(&rig, "pack.aa#one.md")?, "basalt\n\n~ pack.aa#one.md text 1\n\n~ pack.aa#one.md text 2");
    assert_eq!((text(&rig, "pack.aa")?, text(&rig, "pack.aa#two.md")?), ("granite cover".into(), "marl".into()));
    assert_pages_add_up(&rig.kit, "after the placing")
}

#[test]
fn a_document_whose_name_holds_the_signs_of_an_address_is_drawn_and_takes_in_its_page() -> Tested {
    let rig = reading_rig(4)?;
    nest(&rig.converter, "pack.aa", vec![outer("granite"), scan(inner("a%23b:c#d.md", "basalt"), 1, &[1])]);
    rig.kit.tree.put("pack.aa", "the bytes of the pack");
    rig.readable("pack.aa#a%23b:c#d.md", 1)?;
    rig.kit.sync()?;
    assert_eq!(rig.read()?.read, 1);
    rig.kit.sync()?;
    assert_eq!(text(&rig, "pack.aa#a%2523b%3Ac%23d.md")?, "basalt\n\n~ pack.aa#a%23b:c#d.md text 1");
    Ok(())
}

#[test]
fn two_files_of_equal_content_take_in_their_pages_with_one_text() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 2)?;
    nest(&rig.converter, "b.aa", vec![scan(outer("cover of a.aa"), 2, &[1, 2])]);
    rig.kit.tree.put("b.aa", "the bytes of a.aa");
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?, text(&rig, "b.aa")?), (texts("a.aa", 2), texts("a.aa", 2)));
    let copies = rig.kit.search("cover", ROOM)?.hits.into_iter().map(|hit| hit.copies).collect::<Vec<_>>();
    assert_eq!((copies, read_in(&rig)), (vec![vec!["kit/b.aa".to_owned()]], NONE));
    Ok(())
}

#[test]
fn a_long_document_is_found_in_part_before_it_is_whole() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 80)?;
    rig.kit.sync()?;
    let page = |number: u32| packed(&format!("a.aa text {number}"));
    lay(&rig, "a.aa", (1..=31).map(page).collect::<Tested<_>>()?)?;
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?.as_str(), read_in(&rig)), ("cover of a.aa", NONE));
    lay(&rig, "a.aa", (1..=33).map(page).collect::<Tested<_>>()?)?;
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?, row(&rig.kit, "a.aa")?.placed), (texts("a.aa", 33), 33));
    assert_eq!((rig.read()?.read, read_in(&rig)), (47, PageSum { documents: 1, pages: 47 }));
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?, read_in(&rig)), (texts("a.aa", 80), NONE));
    Ok(())
}

#[test]
fn a_change_of_the_word_rules_finds_what_was_read_again_without_asking_the_reader() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 3)?;
    rig.kit.sync()?;
    rig.read()?;
    rig.kit.sync()?;
    let current = rig.kit.collection.snapshot().manifest().clone();
    let aged: Vec<Segment> = current.segments.iter().map(|segment| Segment { rules: 0, ..segment.clone() }).collect();
    let older = Manifest { number: current.number.saturating_add(1), segments: aged, ..current };
    sift_store::publish::publish(rig.kit.files.as_ref(), rig.kit.collection.folder(), &older)?.settle()?;
    let files = Arc::clone(&rig.kit.files);
    let rig = rig.reopened(&files)?;
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?, rig.asked().len()), (texts("a.aa", 3), 3));
    Ok(())
}

#[test]
fn a_passage_that_did_not_change_is_not_encoded_again() -> Tested {
    let rig = reading_rig(4)?;
    let after = Piece { kind: Kind::Heading(1), place: Some(Place::Page(3)), ..piece("The end") };
    let blocks = Body::Blocks(vec![
        piece("a word before"),
        after,
        Piece { place: Some(Place::Page(3)), ..piece("a word after") },
    ]);
    nest(&rig.converter, "a.aa", vec![Readout { body: blocks, ..scan(outer(""), 3, &[1, 2]) }]);
    rig.kit.tree.put("a.aa", "the bytes of the file");
    let tides = Titling { label: "doc_title", title: "Tides", body: "the estuary at dusk" };
    rig.line.headed(&page_name("a.aa", 1), &tides);
    let winds = Titling { label: "doc_title", title: "Winds", body: "the harbor at dawn" };
    rig.line.headed(&page_name("a.aa", 2), &winds);
    let fake = Arc::new(Fake::new("placed"));
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    encoded_sync(&rig.kit, &encoder, EVERY)?;
    let before = fake.encoded().rows;
    rig.read()?;
    encoded_sync(&rig.kit, &encoder, EVERY)?;
    assert_eq!((before, fake.encoded().rows), (2, 4));
    Ok(())
}

#[test]
fn a_kill_at_every_step_of_the_placing_heals_in_the_next_sync() -> Tested {
    for crash in 0.. {
        let rig = reading_rig(4)?;
        rig.scanned("a.aa", 3)?;
        rig.kit.sync()?;
        rig.read()?;
        let faults = &rig.kit.files.faults;
        faults.crash_at(faults.changes().saturating_add(crash));
        let whole = rig.kit.sync().is_ok();
        let files = Arc::new(rig.kit.files.faults.restarted());
        let rig = rig.reopened(&files)?;
        rig.kit.sync()?;
        assert_eq!((text(&rig, "a.aa")?, read_in(&rig)), (texts("a.aa", 3), NONE), "crash {crash}");
        assert_eq!(rig.asked().len(), 3, "crash {crash}");
        if whole {
            assert!(crash > 5, "{crash}");
            return Ok(());
        }
    }
    Ok(())
}

#[test]
fn a_file_that_changed_before_its_pages_were_placed_holds_what_it_says_now() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    rig.read()?;
    nest(&rig.converter, "a.aa", vec![outer("a page of words")]);
    rig.kit.tree.put("a.aa", "other bytes, of another length");
    rig.kit.sync()?;
    assert_eq!((text(&rig, "a.aa")?.as_str(), read_in(&rig)), ("a page of words", NONE));
    Ok(())
}

#[test]
fn a_read_text_that_cannot_be_unpacked_ends_the_sync_with_the_file_it_lies_in() -> Tested {
    let beyond = packed(&"a".repeat((256 << 10) + 1))?;
    let shorter = [&[0x04][..], packed("amber")?.get(1..).unwrap_or_default()].concat();
    let no_text = [&[0x01][..], &squeezed(&[0xff])?].concat();
    for broken in [b"\x05no frame".to_vec(), beyond, shorter, no_text, vec![0x80]] {
        let rig = reading_rig(4)?;
        rig.scanned("a.aa", 2)?;
        rig.kit.sync()?;
        lay(&rig, "a.aa", vec![packed("a.aa text 1")?, broken.clone()])?;
        let layer = rig.kit.collection.snapshot().manifest().pages.last().map(|layer| pages_name(layer.id));
        let file = rig.kit.collection.folder().join(layer.ok_or("a layer of pages")?);
        assert_eq!(rig.kit.sync().err(), Some(Failure::Damaged(file)), "{:?}", broken.get(..9));
    }
    Ok(())
}

#[test]
fn a_damaged_file_of_read_pages_costs_a_second_reading_and_never_a_sync() -> Tested {
    for place in (0..720).step_by(24) {
        let rig = reading_rig(4)?;
        rig.scanned("a.aa", 2)?;
        rig.lot("a.aa", 2, PageLot::Read(whole("the estuary at dusk")))?;
        rig.kit.sync()?;
        rig.read()?;
        let layer = rig.kit.collection.snapshot().manifest().pages.last().map(|layer| pages_name(layer.id));
        rig.kit.files.faults.damage(&rig.kit.collection.folder().join(layer.ok_or("a layer of pages")?), place);
        rig.kit.sync()?;
        rig.read()?;
        rig.kit.sync()?;
        assert_eq!((rig.kit.found("estuary")?.len(), read_in(&rig)), (1, NONE), "{place}");
        assert_pages_add_up(&rig.kit, "after the damage")?;
    }
    Ok(())
}

#[test]
fn the_text_a_model_read_of_one_file_ends_at_32_mebibytes() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 130)?;
    rig.kit.sync()?;
    let most = packed(&"\u{3000}".repeat((256 << 10) / 3))?;
    let beyond = packed(&"beyond ".repeat(20))?;
    lay(&rig, "a.aa", (0..128).map(|_| most.clone()).chain([beyond.clone(), beyond]).collect())?;
    let report = rig.kit.sync()?;
    let left: Vec<String> = report.skipped_files.into_iter().map(|left| left.reason).collect();
    assert_eq!(left, ["is left without 2 of the pages a model read, as their text would pass 32 MiB: split the file"]);
    assert_eq!((rig.kit.found("beyond")?, row(&rig.kit, "a.aa")?.placed), (Vec::new(), 130));
    Ok(())
}
