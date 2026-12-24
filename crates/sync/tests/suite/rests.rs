use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_sync::source::Source;
use sift_sync::{Plan, ROOMS, sync, watched};
use sift_testkit::clock::until;
use sift_testkit::gated::Gated;
use sift_testkit::tree::Tree;

use crate::lossless::lines;
use crate::rig::Rig;
use crate::support::{plan, tag};

type Tested = Result<(), Box<dyn std::error::Error>>;

const LIMIT: Duration = Duration::from_secs(4);
pub(crate) const ROUNDS: usize = 10;
const TOUCHES: usize = 2;
const BACK: &str = "docs/late.jsonl";
const BACK_AGAIN: &str = "docs/late.jsonl#1";
const BURIED: &str = "basalt one";

pub(crate) fn text(number: usize) -> String {
    format!("ferry {} cargo", tag(number))
}

fn seven_segments_with_a_buried_text(rig: &Rig) -> Tested {
    rig.tree.put("docs/old.jsonl", &lines(&[BURIED]));
    for number in 1..70 {
        rig.tree.put(&format!("docs/d{number:03}.txt"), &text(number));
    }
    rig.sync(10)?;
    rig.tree.remove("docs/old.jsonl");
    rig.sync(10)?;
    let mut live = live_rows(&rig.collection);
    live.sort_unstable();
    assert_eq!(live, [9, 10, 10, 10, 10, 10, 10]);
    Ok(())
}

fn eighth_segment(rig: &Rig) -> Result<u64, Failure> {
    rig.craft(&(70..78).map(text).collect::<Vec<String>>())
}

pub(crate) fn listed(collection: &Collection, path: &str) -> bool {
    let snapshot = collection.snapshot();
    matches!(snapshot.catalog().get(collection.working(), path), Ok(Some(_)))
}

pub(crate) fn await_in_time(holds: impl Fn() -> bool) {
    let clock = SystemClock::default();
    let deadline = Deadline::within(&clock, LIMIT);
    until(|| holds() || deadline.passed(&clock));
}

pub(crate) fn live_rows(collection: &Collection) -> Vec<u32> {
    let snapshot = collection.snapshot();
    snapshot.parts().iter().map(|part| part.opened.rows.count().saturating_sub(part.dead.count())).collect()
}

#[test]
fn a_merge_dropped_for_a_text_that_came_back_is_made_in_the_same_sync_once_that_text_is_published() -> Tested {
    let rig = Rig::new()?;
    seven_segments_with_a_buried_text(&rig)?;
    eighth_segment(&rig)?;
    rig.tree.put(BACK, &lines(&[BURIED]));
    let source = Arc::new(Gated::holding(Arc::clone(&rig.tree), BACK));
    let (gate, collection) = (Arc::clone(&source), Arc::clone(&rig.collection));
    let hook = move || {
        gate.open();
        await_in_time(|| listed(&collection, BACK_AGAIN));
        Ok(())
    };
    rig.files.arm(".lex", 0, Box::new(hook));
    let gated: Arc<dyn Source> = source;
    let report = sync(&rig.pool, &rig.collection, gated, plan(10, Duration::from_millis(1)))?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(live_rows(&rig.collection), [78]);
    Ok(())
}

#[test]
fn no_merge_begins_over_a_buried_text_that_came_back_until_that_text_is_published() -> Tested {
    let rig = Rig::staffed(3)?;
    seven_segments_with_a_buried_text(&rig)?;
    rig.tree.put(BACK, &lines(&[BURIED, "granite two"]));
    let (rounds, merged_late) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
    let (nested, heard, told) = (Arc::clone(&rig), Arc::clone(&rounds), Arc::clone(&merged_late));
    let hook = move || {
        eighth_segment(&nested)?;
        let collection = Arc::clone(&nested.collection);
        let merging = move || {
            told.store(listed(&collection, BACK_AGAIN), Ordering::SeqCst);
            Ok(())
        };
        nested.files.arm(".lex", TOUCHES, Box::new(merging));
        let begun = heard.load(Ordering::SeqCst);
        await_in_time(|| heard.load(Ordering::SeqCst) > begun + ROUNDS);
        Ok(())
    };
    rig.files.arm(".text", 0, Box::new(hook));
    let hear = |_| {
        rounds.fetch_add(1, Ordering::SeqCst);
    };
    let planned = Plan { rooms: ROOMS, ..plan(10, Duration::from_millis(1)) };
    let report = watched(&rig.pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), planned, &hear)?;
    assert_eq!((report.added, merged_late.load(Ordering::SeqCst)), (2, true));
    Ok(())
}

#[test]
fn a_sync_that_failed_keeps_no_segment_from_the_merges_of_the_next() -> Tested {
    let rig = Rig::staffed(1)?;
    seven_segments_with_a_buried_text(&rig)?;
    eighth_segment(&rig)?;
    rig.tree.put(BACK, &lines(&[BURIED]));
    rig.tree.put("docs/new.txt", "granite");
    let path = PathBuf::from("store");
    rig.files.arm(".text", 0, Box::new(move || Err(Failure::Refused { path, reason: "the disk is full".to_owned() })));
    let failed = rig.sync(1).err().map(|failure| failure.to_string());
    assert_eq!(failed.as_deref(), Some("store: the disk is full"));
    assert_eq!(live_rows(&rig.collection).len(), 8);
    rig.tree.remove(BACK);
    rig.tree.remove("docs/new.txt");
    rig.sync(1)?;
    assert_eq!(live_rows(&rig.collection), [77]);
    Ok(())
}
