use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread::scope;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::page::PageEnd;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_encode::Encoder;
use sift_proto::block::Piece;
use sift_proto::reading::{PageText, SCAN_LONGEST};
use sift_proto::readout::{Body, Readout};
use sift_store::manifest::{Manifest, Segment};
use sift_store::totals::PageSum;
use sift_sync::{PagesEntered, Plan, ReadingTold, watched};
use sift_testkit::clock::until;
use sift_testkit::converter::{lay, nest};
use sift_testkit::drawer::DrawLot;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::reader::{PageLot, page_name, whole};
use sift_testkit::tree::Tree;

use crate::nested::{Tested, inner, outer};
use crate::paged::{assert_pages_add_up, scan};
use crate::reading_rig::{
    ReadingRig, Titling, all, asked, begun, ended, listed, pages_of, reading_rig, sorted, text, texts, texts_of,
    until_all_arrived,
};

const ROOM: usize = 1 << 14;
const MOST_WINDOW: usize = 8;

fn like(file: &str, number: u32) -> DrawLot {
    DrawLot::Like { file: file.to_owned(), number }
}

#[test]
fn a_folder_of_scans_is_read_with_one_call_for_each_picture_and_then_nothing_is_held() -> Tested {
    let mut rig = reading_rig(4)?;
    rig.side_by_side = 3;
    let files = [("a.aa", 1), ("b.aa", 7), ("c.aa", 8), ("deep/d.aa", 9), ("deep/e.aa", 30)];
    for (name, pages) in files {
        rig.scanned(name, pages)?;
    }
    rig.kit.tree.put("plain.md", "a note without pages");
    let report = rig.read()?;
    assert_eq!((report.failed, report.added, report.reading.entered), (Vec::new(), 6, all(55)));
    let every = files.iter().flat_map(|(name, pages)| pages_of(name, 1..=*pages)).collect();
    assert_eq!(sorted(asked(&rig)), sorted(every));
    for (name, pages) in files {
        assert_eq!(texts(&rig, name)?, texts_of(name, 1..=pages), "{name}");
    }
    assert_eq!((listed(&rig), rig.kit.collection.snapshot().manifest().totals.read), (PageSum::default(), 55));
    assert_pages_add_up(&rig.kit, "after the reading")?;
    assert_eq!((rig.read()?.reading, asked(&rig).len()), (ReadingTold::default(), 55));
    Ok(())
}

#[test]
fn the_document_with_the_fewest_pages_is_drawn_next_in_windows_of_eight() -> Tested {
    let rig = reading_rig(1)?;
    for (name, pages) in [("a.aa", 19), ("b.aa", 8), ("c.aa", 2)] {
        rig.scanned(name, pages)?;
        rig.drawer.at_page(name, 1, until_all_arrived(&rig));
    }
    assert_eq!(rig.read()?.reading.entered, all(29));
    let calls = rig.drawer.calls();
    assert_eq!(calls.iter().map(|call| call.longest).collect::<Vec<u16>>(), [SCAN_LONGEST; 5]);
    let mut left: BTreeMap<&str, usize> = [("a.aa", 19), ("b.aa", 8), ("c.aa", 2)].into();
    for (place, call) in calls.iter().enumerate() {
        let drawn = left.remove(call.name.as_str()).ok_or("a file that is drawn already")?;
        assert_eq!(call.pages.len(), drawn.min(MOST_WINDOW), "{calls:?}");
        assert!(place == 0 || left.values().all(|other| drawn <= *other), "{place}: {calls:?}");
        left.extend((drawn > MOST_WINDOW).then(|| (call.name.as_str(), drawn - MOST_WINDOW)));
    }
    Ok(())
}

#[test]
fn a_scan_inside_another_file_is_drawn_by_its_name_in_that_file() -> Tested {
    let rig = reading_rig(2)?;
    let name = "box/50%: a #1.pdf";
    nest(&rig.converter, "mail.bb", vec![outer("a mail"), scan(inner(name, "a stamp"), 3, &[1, 3])]);
    rig.kit.tree.put("mail.bb", "the bytes of the mail");
    let drawn_as = format!("mail.bb#{name}");
    rig.readable(&drawn_as, 3)?;
    assert_eq!(rig.read()?.reading.entered, all(2));
    assert_eq!(texts(&rig, "mail.bb#box/50%25%3A a %231.pdf")?, texts_of(&drawn_as, [1, 3]));
    assert_eq!(text(&rig, "mail.bb")?, "a mail");
    Ok(())
}

#[test]
fn a_picture_of_another_shape_or_for_another_model_is_read_though_its_pixels_were_read_before() -> Tested {
    let mut rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 2, DrawLot::Narrow { file: "a.aa".to_owned(), number: 1 });
    assert_eq!((rig.read()?.reading.entered, asked(&rig)), (all(2), pages_of("a.aa", [1, 1])));
    rig.model = ContentHash::of(b"another reading model");
    rig.scanned("b.aa", 1)?;
    rig.drawer.page("b.aa", 1, like("a.aa", 1));
    assert_eq!((rig.read()?.reading.entered, asked(&rig)), (all(1), pages_of("a.aa", [1, 1, 1])));
    Ok(())
}

#[test]
fn a_page_of_one_colour_is_read_as_empty_without_the_model() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 3)?;
    rig.drawer.page("a.aa", 2, DrawLot::Blank);
    assert_eq!(rig.read()?.reading.entered, all(3));
    assert_eq!((sorted(asked(&rig)), texts(&rig, "a.aa")?), (pages_of("a.aa", [1, 3]), texts_of("a.aa", [1, 3])));
    Ok(())
}

#[test]
fn a_page_that_ran_into_the_bound_or_a_loop_keeps_its_text_and_counts_as_read_in_part() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 3)?;
    let part = "marl ".repeat(40).trim_end().to_owned();
    for (number, end) in [(1, PageEnd::AtBound), (3, PageEnd::InLoop)] {
        rig.lot("a.aa", number, PageLot::Read(PageText { text: format!("{part} {number}"), end }))?;
    }
    assert_eq!(rig.read()?.reading.entered, PagesEntered { read: 1, cut: 2, refused: 0 });
    let found = text(&rig, "a.aa")?;
    assert_eq!([1, 3].map(|number| found.contains(&format!("{part} {number}"))), [true, true], "{found}");
    let totals = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals.read, totals.cut), (1, 2));
    Ok(())
}

#[test]
fn what_was_read_of_a_scan_is_found_at_its_page_with_the_mark() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 7)?;
    let tides = Titling { label: "doc_title", title: "Tides", body: "the estuary at dusk" };
    rig.line.headed(&page_name("a.aa", 7), &tides);
    assert_eq!(rig.read()?.failures, 0);
    let hit = rig.kit.search("estuary", ROOM)?.hits.into_iter().next().ok_or("a hit")?;
    let found = (hit.at.as_str(), hit.under.as_str(), hit.text.as_str(), hit.marked);
    assert_eq!(found, ("kit/a.aa:15-17", "p7 > Tides", "Tides\n\nthe estuary at dusk", true));
    Ok(())
}

#[test]
fn a_change_of_the_word_rules_finds_what_was_read_again_without_asking_the_reader() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 3)?;
    rig.read()?;
    let current = rig.kit.collection.snapshot().manifest().clone();
    let aged: Vec<Segment> = current.segments.iter().map(|segment| Segment { rules: 0, ..segment.clone() }).collect();
    let older = Manifest { number: current.number.saturating_add(1), segments: aged, ..current };
    sift_store::publish::publish(rig.kit.files.as_ref(), rig.kit.collection.folder(), &older)?.settle()?;
    let files = Arc::clone(&rig.kit.files);
    let rig = rig.reopened(&files)?;
    for read_again in [true, false] {
        let report = if read_again { rig.read()? } else { rig.kit.sync()? };
        assert_eq!((report.failures, texts(&rig, "a.aa")?), (0, texts_of("a.aa", 1..=3)));
        assert_eq!((asked(&rig).len(), rig.drawer.calls().len()), (3, 1), "no page is drawn or asked again");
    }
    Ok(())
}

#[test]
fn a_document_with_pages_to_read_is_encoded_once_when_it_is_whole() -> Tested {
    let rig = reading_rig(4)?;
    let piece = |text: &str, page| Piece {
        kind: Kind::Paragraph,
        text: text.to_owned(),
        place: Some(Place::Page(page)),
        marked: false,
    };
    let blocks = Body::Blocks(vec![piece("a word before", 1), piece("a word after", 3)]);
    lay(&rig.converter, "a.aa", vec![Readout { body: blocks, ..scan(outer(""), 3, &[2]) }]);
    rig.kit.tree.put("a.aa", "the bytes of the file");
    rig.holding("a.aa", &[2])?;
    let fake = Arc::new(Fake::new("placed"));
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let planned = Plan {
        converter: rig.kit.converter.clone(),
        encoder: Some(sift_sync::lent::Lent::kept(encoder)),
        readers: Some(rig.readers()),
        ..crate::support::plan(3, rig.every)
    };
    let hear = |heard| {
        if matches!(heard, sift_sync::Heard::Words(_)) {
            locked(&rig.words).push(sift_sync::Report::default());
        }
    };
    let report = std::thread::scope(|scope| {
        let source = Arc::<Tree>::clone(&rig.kit.tree);
        let reading = scope.spawn(|| watched(&rig.kit.pool, &rig.kit.collection, source, planned, &hear));
        until(|| listed(&rig).documents == 1 && !locked(&rig.words).is_empty() || reading.is_finished());
        assert_eq!(fake.encoded().rows, 0, "nothing of a document that is held is encoded");
        rig.line.let_go("a.aa", 2);
        reading.join().map_err(|_broke| "the sync broke")
    })??;
    let rows = rig.kit.collection.snapshot().manifest().segments.iter().map(|segment| u64::from(segment.rows)).sum();
    assert_eq!((report.encoded, fake.encoded().rows), (rows, rows));
    Ok(())
}

#[test]
fn a_page_whose_text_would_take_what_a_model_read_of_one_file_past_32_mebibytes_is_left_out_and_told() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 4)?;
    for number in [2, 3] {
        rig.lot("a.aa", number, PageLot::Read(whole(&format!("over{}over", " ".repeat((32 << 20) - 16)))))?;
    }
    let report = rig.read()?;
    let left: Vec<String> =
        report.skipped_files.into_iter().map(|left| format!("{} {}", left.path, left.reason)).collect();
    let why = "a.aa is left without 2 of the pages a model read, as their text would pass 32 MiB: split the file";
    assert_eq!((left, report.reading.entered), (vec![why.to_owned()], all(4)));
    assert_eq!((texts(&rig, "a.aa")?, rig.kit.found("over")?.len()), (texts_of("a.aa", [1, 4]), 0));
    Ok(())
}

#[test]
fn a_scan_enters_with_its_pages_while_the_encoder_answers_no_call() -> Tested {
    let fake = Arc::new(Fake::with("m", Manner { pausing_at: Some(0), ..Manner::default() }));
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let rig = ReadingRig { encoder: Some(sift_sync::lent::Lent::kept(encoder)), ..reading_rig(1)? };
    rig.kit.tree.put("note.md", "the ferry leaves at noon");
    rig.scanned("a.aa", 2)?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| texts(&rig, "a.aa").is_ok_and(|held| held == texts_of("a.aa", 1..=2)) || reading.is_finished());
        let waits = !reading.is_finished();
        fake.resume();
        ended(reading).map(|report| (waits, report.encoded, report.passages))
    })?;
    assert_eq!(report, (true, report.2, report.2));
    Ok(())
}
