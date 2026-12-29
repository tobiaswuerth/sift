use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::scope;

use sift_convert::ConvertFault;
use sift_encode::WorkerFault;
use sift_sched::pool::Pool;
use sift_testkit::clock::{Occurrence, until};
use sift_testkit::converter::{Readout, lay, nest, stop_on, turn_after};
use sift_testkit::drawer::DrawLot;
use sift_testkit::memory::stalled_write;
use sift_testkit::reader::PageLot;
use sift_testkit::tree::Tree;

use crate::nested::{Tested, inner, outer};
use crate::paged::scan;
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, ended, held, left_unread, listed, reading_rig, stored, sum, texts, texts_of,
    why_it_failed,
};
use crate::reading_space::lists_picture;
use crate::staged::Staged;
use sift_store::catalog::{Entry, Stamp};

pub(crate) const BYTES: &str = "the same bytes";
const PASSES_STALLED: usize = 200;

pub(crate) fn twins<const N: usize>(names: [&str; N], pages: u32) -> Tested<ReadingRig> {
    let rig = reading_rig(1)?;
    rig.readable("all.aa", pages)?;
    for name in names {
        twin(&rig, name, pages);
    }
    Ok(rig)
}

pub(crate) fn twin(rig: &ReadingRig, name: &str, pages: u32) {
    let (own, numbers) = (name.rsplit_once('/').map_or(name, |(_, own)| own), (1..=pages).collect::<Vec<u32>>());
    lay(&rig.converter, own, vec![scan(outer("one cover"), pages, &numbers)]);
    rig.kit.tree.put(name, BYTES);
    for number in numbers {
        rig.drawer.page(name, number, DrawLot::Like { file: "all.aa".to_owned(), number });
    }
}

pub(crate) fn held_first(rig: &ReadingRig) -> Tested {
    rig.line.outliner.turn_away(WorkerFault::Unreachable("is gone".to_owned()), usize::MAX, |_| true);
    rig.read()?;
    rig.line.outliner.reach();
    Ok(())
}

pub(crate) fn on(tree: &Arc<Tree>, event: impl FnOnce(&Tree) + Send + 'static) -> Occurrence {
    let tree = Arc::clone(tree);
    Box::new(move || event(&tree))
}

#[test]
fn a_new_file_with_the_bytes_of_a_held_one_whose_conversion_fails_costs_the_held_one_nothing() -> Tested {
    let rig = twins(["deep/b.aa"], 2)?;
    held_first(&rig)?;
    rig.kit.tree.put("a.aa", BYTES);
    stop_on(&rig.converter, "a.aa", ConvertFault::Ended("the convert worker ended".to_owned()));
    let converted = Arc::clone(&rig.converter);
    let calls = converted.calls().len();
    let later = Box::new(move || until(|| converted.calls().len() > calls));
    let report = rig.read_from(Arc::new(Staged::over(&rig.kit.tree).before_listing("deep", later)))?;
    assert_eq!(report.failures, 1, "the new file alone");
    assert_eq!((report.reading.entered, held(&rig)?), (all(2), Vec::new()));
    assert_eq!(texts(&rig, "deep/b.aa")?, texts_of("all.aa", 1..=2));
    Ok(())
}

#[test]
fn a_file_with_the_bytes_of_one_that_is_written_to_while_it_is_read_is_held_and_read_by_itself() -> Tested {
    let rig = twins(["a.aa", "b.aa"], 2)?;
    let source = Staged::over(&rig.kit.tree)
        .before_reading("a.aa", on(&rig.kit.tree, |tree| tree.touch("a.aa")))
        .before_reading("a.aa", on(&rig.kit.tree, |tree| tree.put("a.aa", "other bytes, half written")));
    let report = rig.read_from(Arc::new(source))?;
    assert_eq!((report.failures, report.failed.len()), (0, 0));
    assert_eq!((report.reading.entered, texts(&rig, "b.aa")?), (all(2), texts_of("all.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_scan_that_is_written_to_while_it_is_read_is_held_and_named_as_left_with_the_reason() -> Tested {
    let rig = twins(["a.aa"], 2)?;
    let source = Staged::over(&rig.kit.tree)
        .before_reading("a.aa", on(&rig.kit.tree, |tree| tree.touch("a.aa")))
        .before_reading("a.aa", on(&rig.kit.tree, |tree| tree.put("a.aa", "other bytes, half written")));
    let report = rig.read_from(Arc::new(source))?;
    let left = left_unread("a.aa", "changed while it was read: sync again");
    assert_eq!((report.failures, report.reading.left, report.reading.held), (0, left, back(1, 2)));
    Ok(())
}

#[test]
fn a_held_file_that_is_met_after_the_one_with_its_bytes_changed_is_drawn_in_the_same_sync() -> Tested {
    let rig = twins(["a.aa", "deep/b.aa"], 2)?;
    held_first(&rig)?;
    let changed = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&changed);
    let source = Staged::over(&rig.kit.tree)
        .before_reading(
            "a.aa",
            on(&rig.kit.tree, move |tree| {
                tree.put("a.aa", "other bytes, half written");
                seen.store(true, Ordering::SeqCst);
            }),
        )
        .before_listing("deep", Box::new(move || until(|| changed.load(Ordering::SeqCst))));
    let report = rig.read_from(Arc::new(source))?;
    assert_eq!((report.reading.entered, texts(&rig, "deep/b.aa")?), (all(2), texts_of("all.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_held_file_that_is_met_while_the_one_with_its_bytes_is_drawn_takes_over_when_that_one_changes() -> Tested {
    let mut rig = twins(["a.aa", "deep/b.aa"], 2)?;
    held_first(&rig)?;
    rig.kit.pool = Pool::start(2, Arc::clone(&rig.kit.clock))?;
    rig.kit.tree.put("deep/c.md", "a note that is read once the other scan was met");
    let (drawing, met) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (begins, both) = (Arc::clone(&drawing), Arc::clone(&met));
    let meanwhile = on(&rig.kit.tree, move |tree| {
        begins.store(true, Ordering::SeqCst);
        until(|| both.load(Ordering::SeqCst));
        tree.put("a.aa", "other bytes, half written");
    });
    rig.drawer.page("a.aa", 1, DrawLot::StopsOnce(ConvertFault::Ended("the convert worker ended".to_owned())));
    rig.drawer.at_page("a.aa", 1, meanwhile);
    let source = Staged::over(&rig.kit.tree)
        .before_listing("deep", Box::new(move || until(|| drawing.load(Ordering::SeqCst))))
        .before_reading("deep/c.md", Box::new(move || met.store(true, Ordering::SeqCst)));
    let report = rig.read_from(Arc::new(source))?;
    assert_eq!((report.reading.entered, texts(&rig, "deep/b.aa")?), (all(2), texts_of("all.aa", 1..=2)));
    assert_eq!((held(&rig)?, report.reading.left.count), (Vec::new(), 0));
    assert_eq!((rig.read()?.changed, texts(&rig, "deep/b.aa")?), (1, texts_of("all.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_held_file_whose_folder_was_not_listed_while_its_bytes_were_read_enters_without_a_page_more() -> Tested {
    let rig = twins(["a.aa", "deep/b.aa"], 2)?;
    held_first(&rig)?;
    rig.kit.tree.refuse(&["deep"]);
    assert_eq!((rig.read()?.reading.entered, held(&rig)?), (all(2), vec!["deep/b.aa".to_owned()]));
    rig.kit.tree.refuse(&[]);
    let (converted, drawn, pages) = (rig.converter.calls().len(), rig.drawer.calls().len(), asked(&rig).len());
    rig.read()?;
    assert_eq!((held(&rig)?, texts(&rig, "deep/b.aa")?), (Vec::new(), texts_of("all.aa", 1..=2)));
    assert_eq!((rig.converter.calls().len(), rig.drawer.calls().len(), asked(&rig).len()), (converted, drawn, pages));
    Ok(())
}

#[test]
fn a_held_file_whose_folder_cannot_be_listed_stays_held_by_a_sync_without_a_reading_model() -> Tested {
    let rig = twins(["deep/b.aa"], 2)?;
    held_first(&rig)?;
    rig.kit.tree.refuse(&["deep"]);
    rig.kit.sync()?;
    assert_eq!(held(&rig)?, ["deep/b.aa"]);
    Ok(())
}

#[test]
fn a_file_met_before_another_with_its_bytes_is_converted_takes_over_when_that_one_changes() -> Tested {
    let mut rig = twins(["a.aa", "b.aa"], 10)?;
    rig.kit.pool = Pool::start(2, Arc::clone(&rig.kit.clock))?;
    rig.kit.tree.put("z.md", "a note that is read once the other scan was met");
    let changed = Arc::new(AtomicBool::new(false));
    for name in ["a.aa", "b.aa"] {
        let changed = Arc::clone(&changed);
        let change = move |tree: &Tree| {
            if !changed.swap(true, Ordering::SeqCst) {
                tree.put(name, "other bytes, half written");
            }
        };
        rig.drawer.at_page(name, 1, on(&rig.kit.tree, change));
    }
    rig.converter.hold();
    let met = Arc::clone(&rig.converter);
    let source = Staged::over(&rig.kit.tree).before_reading("z.md", Box::new(move || met.release()));
    let report = rig.read_from(Arc::new(source))?;
    assert_eq!((report.failures, report.reading.entered), (0, all(10)));
    let drawn: Vec<String> = rig.drawer.calls().into_iter().map(|call| call.name).collect();
    assert_eq!(drawn, ["a.aa", "b.aa"], "the one that changed, then the other");
    Ok(())
}

#[test]
fn documents_whose_last_pages_end_the_model_leave_room_for_the_next_and_the_sync_ends() -> Tested {
    let rig = twins(["a.aa", "b.aa"], 300)?;
    for name in ["a.aa", "b.aa"] {
        rig.kit.tree.put(name, &format!("the bytes of {name}"));
        rig.drawer.page(name, 300, DrawLot::Like { file: name.to_owned(), number: 300 });
        rig.holding(name, &[300])?;
    }
    let first = scope(|scope| {
        let reading = begun(scope, &rig);
        let kept = || stored(&rig, "all.aa", 1..=299).is_ok_and(|read| read.len() == 299);
        let drawn = || ["a.aa", "b.aa"].iter().all(|name| lists_picture(&rig, name, 300).is_ok_and(|listed| listed));
        until(|| listed(&rig) == sum(2, 600) && kept() && drawn() || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    assert_eq!(first.reading.held, back(2, 2));
    rig.line.recall().end();
    rig.line.end();
    rig.scanned("c.aa", 2)?;
    for (name, number) in [("a.aa", 300), ("b.aa", 300), ("c.aa", 1), ("c.aa", 2)] {
        rig.lot(name, number, PageLot::Ends)?;
    }
    let told = rig.read()?.reading;
    let why = why_it_failed(&told).to_owned();
    assert!(why.starts_with("the reading model ended on every page it had to write for"), "{why}");
    assert_eq!((told.held, asked(&rig).len() >= 12), (back(3, 4), true), "each of the four was asked three times");
    Ok(())
}

fn noted_as_unsettled(rig: &ReadingRig, path: &str) -> bool {
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    let noted = |entry: &Entry| entry.state.stamp() == Some(Stamp::UNSETTLED);
    snapshot.catalog().get(io, path).is_ok_and(|entry| entry.as_ref().is_some_and(noted))
}

fn pack_twice(rig: &ReadingRig, readouts: &[Readout]) {
    for name in ["p.bb", "q.bb"] {
        nest(&rig.converter, name, readouts.to_vec());
        rig.kit.tree.put(name, "the bytes of the pack");
        rig.drawer.page(&format!("{name}#one.md"), 1, DrawLot::Like { file: "all.aa".to_owned(), number: 1 });
    }
}

#[test]
fn twin_archives_read_in_turns_that_hold_a_scan_are_not_read_again_once_what_is_new_in_them_has_entered() -> Tested {
    let mut rig = reading_rig(1)?;
    rig.kit.pool = Pool::start(2, Arc::clone(&rig.kit.clock))?;
    turn_after(&rig.converter, 1);
    rig.readable("all.aa", 1)?;
    let (list, two) = (outer("the list"), inner("two.md", "a note about the ferry"));
    pack_twice(&rig, &[list.clone(), two.clone()]);
    rig.read()?;
    let one = scan(inner("one.md", "cover of one"), 1, &[1]);
    pack_twice(&rig, &[list, one, two, inner("three.md", "a note about the quay")]);
    let sealing = stalled_write(&rig.kit.files.faults, ".lex");
    rig.looks.store(0, Ordering::SeqCst);
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        let noted = || ["p.bb", "q.bb"].iter().any(|path| noted_as_unsettled(&rig, path));
        until(|| noted() || rig.looks.load(Ordering::SeqCst) > PASSES_STALLED || reading.is_finished());
        sealing.end();
        ended(reading)
    })?;
    assert_eq!((report.failures, texts(&rig, "q.bb#one.md")?), (0, texts_of("all.aa", [1])));
    let calls = rig.converter.calls().len();
    assert_eq!((rig.read()?.unchanged, rig.converter.calls().len()), (8, calls));
    Ok(())
}
