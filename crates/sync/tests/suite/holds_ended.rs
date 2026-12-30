use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::scope;

use sift_convert::ConvertFault;
use sift_core::held::locked;
use sift_encode::WorkerFault;
use sift_sched::pool::Pool;
use sift_sync::HeldBack;
use sift_testkit::clock::until;
use sift_testkit::converter::{lay, nest, stop_on, turn_after};
use sift_testkit::drawer::DrawLot;
use sift_testkit::gated::Gated;
use sift_testkit::memory::stalled_write;
use sift_testkit::reader::PageLot;
use sift_testkit::tree::{Leaf, Tree};

use crate::held_twins::{held_first, on, twin, twins};
use crate::nested::{Tested, inner, outer};
use crate::paged::scan;
use crate::reading_rig::{ReadingRig, all, asked, back, ended, held, listed, reading_rig, sum, text, texts, texts_of};
use crate::staged::Staged;

const CONTROL_SIDE: u32 = 64;
const MANY_LOOKS: usize = 10;
const NEWER: &str = "other bytes of a.aa";

fn held_with_an_older_version() -> Tested<(ReadingRig, Leaf)> {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.read()?;
    let older = rig.kit.tree.exchange("a.aa", None).ok_or("the older version")?;
    lay(&rig.converter, "a.aa", vec![scan(outer("the second cover"), 1, &[1])]);
    rig.kit.tree.put("a.aa", NEWER);
    rig.drawer.page("a.aa", 1, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    held_first(&rig)?;
    assert_eq!((listed(&rig), text(&rig, "a.aa")?), (sum(1, 1), "cover of a.aa\n\n~ a.aa text 1".to_owned()));
    Ok((rig, older))
}

#[test]
fn a_file_put_back_with_its_old_size_and_time_lets_the_newer_version_go_that_was_held() -> Tested {
    for with_a_model in [true, false] {
        let (rig, older) = held_with_an_older_version()?;
        rig.kit.tree.exchange("a.aa", Some(older));
        let told = if with_a_model { rig.read()? } else { rig.kit.sync()? };
        assert_eq!((listed(&rig), told.reading.held), (sum(0, 0), HeldBack::default()), "a model: {with_a_model}");
        assert_eq!((told.unchanged, text(&rig, "a.aa")?.as_str()), (1, "cover of a.aa\n\n~ a.aa text 1"));
    }
    Ok(())
}

#[test]
fn a_file_that_entered_without_a_model_and_was_then_held_is_held_no_more_once_the_model_is_taken_out() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    held_first(&rig)?;
    assert_eq!(listed(&rig), sum(1, 2));
    let told = rig.kit.sync()?;
    assert_eq!((listed(&rig), told.reading.held), (sum(0, 0), HeldBack::default()));
    assert_eq!((held(&rig)?, text(&rig, "a.aa")?.as_str()), (Vec::new(), "cover of a.aa"));
    assert_eq!(rig.read()?.reading.entered, all(2));
    Ok(())
}

#[test]
fn a_held_file_that_cannot_be_converted_just_now_is_counted_with_its_pages() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 3)?;
    held_first(&rig)?;
    rig.kit.tree.touch("a.aa");
    stop_on(&rig.converter, "a.aa", ConvertFault::Unreachable("no convert worker can be started".to_owned()));
    let told = rig.read()?;
    assert_eq!((told.failures, told.reading.held), (1, back(1, 3)));
    Ok(())
}

#[test]
fn a_new_file_with_the_bytes_of_a_held_one_enters_though_that_hold_ends_while_the_new_one_is_converted() -> Tested {
    let mut rig = twins(["a.aa"], 2)?;
    held_first(&rig)?;
    rig.kit.pool = Pool::start(2, Arc::clone(&rig.kit.clock))?;
    let stall = stalled_write(&rig.kit.files.faults, "catalog");
    let (met, released) = (Arc::clone(&stall), Arc::clone(&stall));
    twin(&rig, "deep/b.aa", 2);
    rig.kit.tree.put("a.aa", "other bytes, encrypted");
    stop_on(&rig.converter, "a.aa", ConvertFault::Refused("is encrypted".to_owned()));
    let source = Staged::over(&rig.kit.tree).before_reading("deep/b.aa", Box::new(move || until(|| met.met())));
    let calls = Arc::clone(&rig.converter);
    let report = scope(|scope| {
        scope.spawn(move || {
            until(|| calls.calls().iter().any(|name| name == "b.aa"));
            released.end();
        });
        rig.read_from(Arc::new(source)).map_err(|failure| failure.to_string())
    })?;
    assert_eq!((report.failures, held(&rig)?), (1, Vec::new()));
    assert_eq!(texts(&rig, "deep/b.aa")?, texts_of("all.aa", 1..=2));
    Ok(())
}

#[test]
fn a_held_file_met_while_the_document_it_shares_is_being_published_enters_in_the_same_sync() -> Tested {
    let mut rig = twins(["a.aa", "deep/b.aa"], 2)?;
    held_first(&rig)?;
    rig.segment_rows = 1;
    rig.kit.pool = Pool::start(2, Arc::clone(&rig.kit.clock))?;
    rig.kit.tree.put("deep/c.md", "a note that is read once the other scan was met");
    let stall = stalled_write(&rig.kit.files.faults, "catalog");
    let (met, released) = (Arc::clone(&stall), stall);
    let source = Staged::over(&rig.kit.tree)
        .before_listing("deep", Box::new(move || until(|| met.met())))
        .before_reading("deep/c.md", Box::new(move || released.end()));
    let report = rig.read_from(Arc::new(source))?;
    assert_eq!((held(&rig)?, report.reading.held), (Vec::new(), HeldBack::default()));
    assert_eq!(texts(&rig, "deep/b.aa")?, texts_of("all.aa", 1..=2));
    Ok(())
}

#[test]
fn a_file_left_before_its_twin_is_met_and_left_again_with_it_is_counted_once() -> Tested {
    let mut rig = twins(["a.aa", "deep/b.aa"], 2)?;
    rig.scanned("z.aa", 5)?;
    held_first(&rig)?;
    rig.kit.pool = Pool::start(2, Arc::clone(&rig.kit.clock))?;
    let left = Arc::new(AtomicBool::new(false));
    let next_is_drawn = Arc::clone(&left);
    rig.drawer.at_page("z.aa", 1, Box::new(move || next_is_drawn.store(true, Ordering::SeqCst)));
    let change = |name: &'static str| on(&rig.kit.tree, move |tree| tree.put(name, "other bytes, half written"));
    let source = Staged::over(&rig.kit.tree)
        .before_reading("a.aa", change("a.aa"))
        .before_listing("deep", Box::new(move || until(|| left.load(Ordering::SeqCst))))
        .before_reading("deep/b.aa", change("deep/b.aa"));
    let told = rig.read_from(Arc::new(source))?.reading.left;
    let named: Vec<&str> = told.named.iter().map(|one| one.path.as_str()).collect();
    assert_eq!((told.count, named), (2, vec!["a.aa", "deep/b.aa"]));
    Ok(())
}

#[test]
fn a_store_that_fails_while_a_page_that_proves_something_waits_for_the_agent_ends_the_sync() -> Tested {
    let mut rig = reading_rig(1)?;
    rig.kit.pool = Pool::start(2, Arc::clone(&rig.kit.clock))?;
    rig.scanned("a.aa", 1)?;
    rig.lot("a.aa", 1, PageLot::Ends)?;
    let away = WorkerFault::NotNow("the agent does not answer".to_owned());
    rig.line.outliner.turn_away(away, usize::MAX, |page| page.width() == CONTROL_SIDE);
    let faults = &rig.kit.files.faults;
    let ends = scope(|scope| {
        rig.kit.tree.put("deep/z.md", "a note that comes last");
        let (line, files) = (Arc::downgrade(&rig.line), Arc::clone(&rig.kit.files));
        let looked = move || line.upgrade().is_none_or(|line| line.outliner.looked().len() > MANY_LOOKS);
        let source = Staged::over(&rig.kit.tree).before_reading(
            "deep/z.md",
            Box::new(move || {
                until(&looked);
                files.faults.crash_at(files.faults.changes());
            }),
        );
        let reading = scope.spawn(|| rig.read_from(Arc::new(source)).map_err(|failure| failure.to_string()));
        ended(reading)
    });
    assert!(ends.is_err() && faults.crashed(), "{ends:?}");
    Ok(())
}

#[test]
fn an_archive_read_in_turns_whose_page_is_being_drawn_when_its_last_row_enters_is_drawn_and_read_once() -> Tested {
    let rig = reading_rig(1)?;
    turn_after(&rig.converter, 1);
    let cover = scan(outer("the cover of the pack"), 1, &[1]);
    let pack = vec![cover, inner("one.md", "a note about the ferry"), inner("two.md", "a note about the quay")];
    nest(&rig.converter, "p.bb", pack);
    rig.kit.tree.put("p.bb", "the bytes of the pack");
    rig.readable("p.bb", 1)?;
    rig.kit.tree.put("z.txt", "a note that is met last");
    let (drawing, settled) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (begins, ends) = (Arc::clone(&drawing), Arc::clone(&settled));
    let meanwhile = move |_tree: &Tree| {
        begins.store(true, Ordering::SeqCst);
        until(|| ends.load(Ordering::SeqCst));
    };
    rig.drawer.at_page("p.bb", 1, on(&rig.kit.tree, meanwhile));
    let gated = Arc::new(Gated::holding(Arc::clone(&rig.kit.tree), "z.txt"));
    let source = Arc::clone(&gated);
    let report = scope(|scope| {
        let reading = scope.spawn(|| rig.read_from(source).map_err(|failure| failure.to_string()));
        until(|| drawing.load(Ordering::SeqCst) || reading.is_finished());
        gated.open();
        until(|| !locked(&rig.settled).is_empty() || reading.is_finished());
        settled.store(true, Ordering::SeqCst);
        ended(reading)
    })?;
    assert_eq!((report.reading.entered, report.failures, held(&rig)?), (all(1), 0, Vec::<String>::new()));
    assert_eq!((asked(&rig).len(), rig.drawer.calls().len()), (1, 1));
    assert_eq!(texts(&rig, "p.bb")?, texts_of("p.bb", [1]));
    Ok(())
}
