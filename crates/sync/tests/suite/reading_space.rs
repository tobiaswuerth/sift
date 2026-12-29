use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{ScopedJoinHandle, scope};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::WorkerFault;
use sift_proto::page::Picture;
use sift_store::holds::lists;
use sift_store::readings::ReadingStep;
use sift_sync::WithoutRoom;
use sift_testkit::clock::until;
use sift_testkit::converter::{lay, nest};
use sift_testkit::drawer::DrawLot;
use sift_testkit::gated::Gated;
use sift_testkit::memory::stalled_write;
use sift_testkit::reader::PageLot;
use sift_testkit::seeded::Seeded;

use crate::kept_readings::overlaid;
use crate::nested::{Tested, inner, outer};
use crate::paged::scan;
use crate::reading_rig::{
    Read, ReadingRig, all, asked, back, begun, ended, failed, hash_shown, held, listed, named, picture_of, reading_rig,
    stored, sum, texts, texts_of, why_it_failed,
};
use crate::space::{space, spaced};
use crate::support::put;

const LOOKS_FOR_BOTH: usize = 50;
const MOST_BATCH: u64 = 8 << 20;
const HELD_TOGETHER: u64 = 1_000;
const PAGES_IN_HAND: usize = 256;
const SCANS: usize = 300;
const MET_AT_ONCE: usize = 400;

fn on_a_measured_disk() -> Tested<ReadingRig> {
    let (mut rig, mut kit) = (reading_rig(1)?, spaced()?);
    kit.converter = rig.kit.converter.take();
    rig.kit = kit;
    Ok(rig)
}

fn needing(short: &WithoutRoom) -> Vec<String> {
    short.named.iter().filter(|file| file.needed > short.free).map(|file| file.path.clone()).collect()
}

#[test]
fn a_document_is_not_held_in_the_space_that_a_merge_under_way_needs() -> Tested {
    let rig = on_a_measured_disk()?;
    space(&rig.kit, 0);
    put(&rig.kit, 0, 24);
    let needed = rig.kit.sync()?.waiting.ok_or("the merge waits for space")?.needed;
    rig.scanned("a.aa", 2)?;
    space(&rig.kit, needed + 1);
    let (stall, gated) =
        (stalled_write(&rig.kit.files.faults, ".text"), Arc::new(Gated::holding(Arc::clone(&rig.kit.tree), "a.aa")));
    let source = Arc::clone(&gated);
    let report = scope(|scope| {
        let reading = scope.spawn(|| rig.read_from(source).map_err(|failure| failure.to_string()));
        until(|| stall.met() || reading.is_finished());
        gated.open();
        until(|| rig.converter.calls().len() == 1 || reading.is_finished());
        stall.end();
        ended(reading)
    })?;
    let short = report.reading.without_room.ok_or("the scan waits for space")?;
    assert_eq!((short.count, short.free, needing(&short)), (1, 1, ["a.aa"].map(str::to_owned).to_vec()));
    assert_eq!((held(&rig)?, report.failures), (Vec::new(), 0));
    space(&rig.kit, 1 << 30);
    assert_eq!(rig.read()?.reading.entered, all(2));
    Ok(())
}

#[test]
fn every_file_without_room_is_named_once_though_two_hold_the_same_bytes() -> Tested {
    let rig = on_a_measured_disk()?;
    for name in ["a.aa", "z.aa"] {
        lay(&rig.converter, name, vec![scan(outer("one cover"), 1, &[1])]);
        rig.kit.tree.put(name, "the same bytes");
    }
    space(&rig.kit, 10);
    let report = rig.read()?;
    let short = report.reading.without_room.ok_or("two files wait for space")?;
    assert_eq!((short.count, short.free, rig.converter.calls().len()), (2, 10, 1));
    assert_eq!(needing(&short), ["a.aa", "z.aa"]);
    assert_eq!((report.failures, report.reading.held, report.reading.ended), (0, back(0, 0), None));
    Ok(())
}

#[test]
fn an_archive_with_a_scan_that_had_no_room_is_read_again_once_there_is_space() -> Tested {
    let rig = on_a_measured_disk()?;
    let one = scan(inner("one.md", "cover of one"), 1, &[1]);
    nest(&rig.converter, "pack.bb", vec![outer("the list"), one]);
    rig.kit.tree.put("pack.bb", "the bytes of the pack");
    rig.readable("pack.bb#one.md", 1)?;
    space(&rig.kit, 10);
    let short = rig.read()?.reading.without_room.ok_or("the scan waits for space")?;
    assert_eq!(needing(&short), ["pack.bb#one.md"]);
    space(&rig.kit, 1 << 30);
    assert_eq!(
        (rig.read()?.reading.entered, texts(&rig, "pack.bb#one.md")?),
        (all(1), texts_of("pack.bb#one.md", [1]))
    );
    Ok(())
}

fn until_the_step_is_over(rig: &ReadingRig, reading: &ScopedJoinHandle<'_, Read>) {
    let looks = rig.looks.load(Ordering::SeqCst);
    until(|| rig.looks.load(Ordering::SeqCst) > looks || reading.is_finished());
}

#[test]
fn a_lost_reading_that_two_scans_show_is_asked_for_once_and_the_second_scan_waits_for_the_next_sync() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.scanned("b.aa", 2)?;
    rig.drawer.page("b.aa", 1, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
    rig.drawer.page("b.aa", 2, DrawLot::Like { file: "a.aa".to_owned(), number: 2 });
    rig.holding("a.aa", &[2])?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        let drawn = || rig.drawer.given() == 4 && listed(&rig) == sum(2, 4);
        until(|| drawn() && stored(&rig, "a.aa", [1]).is_ok_and(|read| read.len() == 1) || reading.is_finished());
        until_the_step_is_over(&rig, &reading);
        let damaged = overlaid(&rig, ReadingStep::Region(0), b"\x05no frame").map_err(|failure| failure.to_string());
        let held_back = rig.holding("a.aa", &[1]).map_err(|failure| failure.to_string());
        rig.line.let_go("a.aa", 2);
        until(|| asked(&rig).len() == 3 || reading.is_finished());
        (0..LOOKS_FOR_BOTH).for_each(|_look| until_the_step_is_over(&rig, &reading));
        rig.line.let_go("a.aa", 1);
        let report = ended(reading);
        damaged.and(held_back).and(report)
    })?;
    assert_eq!(report.reading.lost_readings, named(&["a.aa", "b.aa"]));
    rig.read()?;
    assert_eq!((held(&rig)?, asked(&rig).len()), (Vec::new(), 3));
    assert_eq!((texts(&rig, "a.aa")?, texts(&rig, "b.aa")?), (texts_of("a.aa", 1..=2), texts_of("a.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_reading_that_was_lost_before_its_document_was_whole_is_named_and_asked_for_once_more() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.holding("a.aa", &[2])?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored(&rig, "a.aa", [1]).is_ok_and(|read| read.len() == 1) || reading.is_finished());
        until_the_step_is_over(&rig, &reading);
        let damaged = overlaid(&rig, ReadingStep::Region(0), b"\x05no frame").map_err(|failure| failure.to_string());
        rig.line.let_go("a.aa", 2);
        let report = ended(reading);
        damaged.and(report)
    })?;
    let told = &report.reading;
    assert_eq!((&told.lost_readings, told.held, told.entered), (&named(&["a.aa"]), back(0, 0), all(2)));
    assert_eq!((told.left.count, report.failures, texts(&rig, "a.aa")?), (0, 0, texts_of("a.aa", 1..=2)));
    assert_eq!(asked(&rig).len(), 3);
    Ok(())
}

pub(crate) fn lists_picture(rig: &ReadingRig, name: &str, number: u32) -> Tested<bool> {
    let (snapshot, picture) = (rig.kit.collection.snapshot(), hash_shown(&picture_of(name, number)?));
    Ok(lists(rig.kit.collection.working(), snapshot.holds(), &picture)?)
}

#[test]
fn what_is_at_the_model_is_still_read_when_no_page_can_be_drawn_any_more() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 12)?;
    rig.holding("a.aa", &[1])?;
    scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| lists_picture(&rig, "a.aa", 12).is_ok_and(|listed| listed) || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    rig.line.recall().end();
    rig.line.end();
    rig.readable("a.aa", 12)?;
    rig.holding("a.aa", &[8])?;
    let gone = sift_convert::ConvertFault::Unreachable("sift-convert was not found".to_owned());
    rig.drawer.page("a.aa", 9, DrawLot::Stops(gone));
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| rig.drawer.calls().iter().any(|call| call.pages.contains(&9)) || reading.is_finished());
        until(|| stored(&rig, "a.aa", 1..=7).is_ok_and(|read| read.len() == 7) || reading.is_finished());
        rig.line.let_go("a.aa", 8);
        ended(reading)
    })?;
    let why = "no page is drawn: sift-convert was not found";
    assert_eq!((report.reading.ended, report.reading.held), (Some(failed(why)), back(1, 4)));
    assert_eq!(stored(&rig, "a.aa", 1..=12)?.len(), 8);
    Ok(())
}

#[test]
fn no_more_pages_than_the_window_holds_are_drawn_before_the_model_answers() -> Tested {
    let rig = reading_rig(1)?;
    for number in 0..SCANS {
        rig.scanned(&format!("scan{number:03}.aa"), 1)?;
        rig.holding(&format!("scan{number:03}.aa"), &[1])?;
    }
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(300, 300) && !locked(&rig.words).is_empty() || reading.is_finished());
        until(|| rig.drawer.calls().len() > PAGES_IN_HAND || reading.is_finished());
        let first = rig.line.fake().asked(1).concat();
        rig.line.let_go(first.strip_suffix(" page 1").unwrap_or_default(), 1);
        until(|| rig.drawer.calls().len() > PAGES_IN_HAND + 1 || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    let drawn: usize = rig.drawer.calls().iter().map(|call| call.pages.len()).sum();
    assert_eq!(drawn, PAGES_IN_HAND + 2, "one more is taken up for the one that was read");
    assert_eq!((report.reading.held.pages_left, asked(&rig).len()), (299, 2));
    Ok(())
}

#[test]
fn a_page_that_ends_the_model_and_that_more_scans_show_than_are_in_hand_at_once_ends_the_reading() -> Tested {
    let rig = reading_rig(1)?;
    rig.lot("all.aa", 1, PageLot::Ends)?;
    for number in 0..SCANS {
        let name = format!("scan{number:03}.aa");
        rig.scanned(&name, 1)?;
        rig.drawer.page(&name, 1, DrawLot::Like { file: "all.aa".to_owned(), number: 1 });
    }
    let told = rig.read()?.reading;
    let why = why_it_failed(&told).to_owned();
    assert!(why.starts_with("the reading model ended on every page it had to write for"), "{why}");
    assert_eq!((told.held, asked(&rig).len()), (back(300, 300), 3));
    Ok(())
}

#[test]
fn held_scans_that_are_met_while_the_model_is_asked_are_all_counted_and_read() -> Tested {
    let gone = ReadingRig { unread: Some("the model is gone".to_owned()), ..reading_rig(1)? };
    for number in 0..MET_AT_ONCE {
        gone.scanned(&format!("scan{number:03}.aa"), 1)?;
    }
    gone.read()?;
    let rig = ReadingRig { unread: None, ..gone };
    locked(&rig.words).clear();
    let words = Arc::clone(&rig.words);
    let once_all_are_met = move |_: &Picture| {
        until(|| !locked(&words).is_empty());
        false
    };
    rig.line.outliner.turn_away(WorkerFault::Crowded, 1, once_all_are_met);
    assert_eq!((rig.read()?.reading.entered, held(&rig)?.len()), (all(u64::try_from(MET_AT_ONCE)?), 0));
    Ok(())
}

#[test]
fn a_thousand_scans_of_one_page_are_held_in_a_few_files() -> Tested {
    let rig = reading_rig(1)?;
    let rig = ReadingRig { every: Duration::from_mins(1), unread: Some("the model is gone".to_owned()), ..rig };
    for number in 0..HELD_TOGETHER {
        rig.scanned(&format!("scan{number:04}.aa"), 1)?;
    }
    let before = rig.kit.files.faults.changes();
    let report = rig.read()?;
    let manifest = rig.kit.collection.snapshot().manifest().clone();
    let changes = rig.kit.files.faults.changes().saturating_sub(before);
    assert_eq!((report.reading.held.documents, manifest.holds.len()), (HELD_TOGETHER, 2));
    assert!(changes < 100, "{changes} changes of files");
    Ok(())
}

pub(crate) fn letter(seeded: &mut Seeded) -> char {
    u8::try_from(seeded.below(57)).map_or('A', |place| char::from(b'A'.saturating_add(place)))
}

fn heavy(rig: &ReadingRig, name: &str, letters: usize) {
    let mut seeded = Seeded::new(letters.try_into().unwrap_or(7));
    let text: String = (0..letters).map(|_| letter(&mut seeded)).collect();
    lay(&rig.converter, name, vec![scan(outer(&text), 1, &[1])]);
    rig.kit.tree.put(name, &format!("the bytes of {name}"));
}

#[test]
fn held_documents_are_written_together_up_to_a_bound_and_a_larger_one_by_itself() -> Tested {
    let rig = reading_rig(1)?;
    let rig = ReadingRig { every: Duration::from_mins(1), unread: Some("the model is gone".to_owned()), ..rig };
    for (name, letters) in [("a.aa", 3 << 20), ("b.aa", 3 << 20), ("c.aa", 3 << 20), ("d.aa", 3 << 20)] {
        heavy(&rig, name, letters);
    }
    rig.read()?;
    let lengths = || -> Vec<u64> {
        rig.kit.collection.snapshot().manifest().holds.iter().map(|held| held.layer.imprint.length).collect()
    };
    let together = lengths();
    assert_eq!(together.len(), 3, "two files of documents and one of paths: {together:?}");
    assert!(together.iter().all(|length| *length <= MOST_BATCH + MOST_BATCH / 8), "{together:?}");
    heavy(&rig, "e.aa", 12 << 20);
    rig.read()?;
    assert!(lengths().iter().any(|length| *length > MOST_BATCH), "{:?}", lengths());
    Ok(())
}

#[test]
fn a_document_that_spills_while_it_is_written_is_held_only_where_both_copies_fit() -> Tested {
    let rig = on_a_measured_disk()?;
    let rig = ReadingRig { unread: Some("the model is gone".to_owned()), ..rig };
    heavy(&rig, "a.aa", 24 << 20);
    space(&rig.kit, 30 << 20);
    let short = rig.read()?.reading.without_room.ok_or("there is no room for both copies")?;
    let needed = short.named.iter().map(|file| file.needed).max().unwrap_or(0);
    assert!(needed > 32 << 20, "{needed} bytes");
    space(&rig.kit, needed + 1);
    let told = rig.read()?.reading;
    assert_eq!((told.without_room, told.held), (None, back(1, 1)));
    Ok(())
}
