use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::Encoder;
use sift_index::snapshot::vectorless;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_sync::naming::MOST_NAMED_FILES;
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::{Plan, Report, sync};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner, at_hand};
use sift_testkit::kit::{Kit, synced_in_order};
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::numberless::{Synced, blank_rows, named, numberless, put_void, synced};
use crate::rig::{Hooked, Rig};
use crate::support::{plan, put, rows, run, tag, vectors};

const STATES_TO_SKIP: usize = 4;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn put_copies(kit: &Kit, count: usize) {
    for number in 0..count {
        kit.tree.put(&format!("copy/c{number:03}.txt"), &format!("void {} cargo\n", tag(number)));
    }
}

fn words(kit: &Kit) -> Result<Report, Failure> {
    run(kit, plan(1_000, Duration::from_millis(5)))
}

fn assert_reported(report: &Report, passages: u64, files: usize) {
    let told = (report.meaning.as_deref(), report.numberless, report.numberless_files.len());
    assert_eq!(told, (None, passages, files));
}

#[test]
fn a_file_that_takes_over_a_passage_without_a_vector_is_named_by_its_own_sync() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 20);
    put_void(&kit, 1);
    assert_eq!(synced(&kit, numberless(), None)?.report.numberless, 1);
    put_copies(&kit, 1);
    let Synced { report, fake } = synced(&kit, numberless(), None)?;
    assert_eq!((report.meaning, report.encoded, report.numberless), (None, 1, 2));
    assert_eq!(report.numberless_files, named(&["copy/c000.txt", "void/v000.txt"]));
    assert_eq!((fake.encoded().rows, vectors(&kit), blank_rows(&kit)?), (2, 22, 2));
    Ok(())
}

fn failing_once(kit: &Kit, segment_rows: usize, call: u64) -> Result<Report, Failure> {
    let (pausing_bulk_at, failing_from, before) = (Some(call), Some(call), vectors(kit));
    let fake = Arc::new(Fake::with("m", Manner { pausing_bulk_at, failing_from, most_rows: Some(4), ..numberless() }));
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    std::thread::scope(|scope| {
        let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(segment_rows, Duration::from_millis(5)) };
        let running = scope.spawn(|| run(kit, asked));
        until(|| vectors(kit) > before);
        fake.resume();
        running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

#[test]
fn a_passage_taken_over_without_a_vector_is_named_though_the_model_fails_after_it() -> Tested {
    let kit = Kit::new()?;
    put_void(&kit, 1);
    assert_reported(&synced(&kit, numberless(), None)?.report, 1, 1);
    put_copies(&kit, 1);
    put(&kit, 0, 1);
    let report = failing_once(&kit, 1, 0)?;
    assert_eq!(report.meaning.as_deref(), Some("the fake encoder was told to fail, at call 0"));
    assert_eq!((report.numberless, report.numberless_files), (1, named(&["copy/c000.txt"])));
    assert_eq!((rows(&kit), vectors(&kit), blank_rows(&kit)?), (3, 2, 2));
    Ok(())
}

#[test]
fn a_passage_taken_over_without_a_vector_is_not_named_when_only_passages_before_it_were_published() -> Tested {
    let kit = Kit::new()?;
    let (ferries, last) = ("ferry cargo amber cedar granite\n\n".repeat(2_000), "# Hold\n\nvoid\n");
    kit.tree.put("hold.md", last);
    assert_reported(&synced(&kit, numberless(), None)?.report, 1, 1);
    kit.tree.put("long.md", &format!("# Quay\n\n{ferries}{last}"));
    let report = failing_once(&kit, 1_000, 1)?;
    assert_eq!(report.meaning.as_deref(), Some("the fake encoder was told to fail, at call 1"));
    assert_eq!((rows(&kit), vectors(&kit), blank_rows(&kit)?), (53, 4, 1));
    assert_eq!((report.numberless, report.numberless_files), (0, Vec::new()));
    let again = synced(&kit, numberless(), None)?.report;
    assert_eq!((again.meaning, again.numberless_files), (None, named(&["hold.md", "long.md"])));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (rows(&kit), 2));
    Ok(())
}

#[test]
fn passages_taken_over_without_a_vector_leave_the_limit_to_the_ones_the_model_judged() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 400);
    put_void(&kit, MOST_NUMBERLESS);
    assert_reported(&synced(&kit, numberless(), None)?.report, 100, 100);
    put_copies(&kit, MOST_NUMBERLESS);
    kit.tree.put("void/new.txt", "void and new");
    let report = synced(&kit, numberless(), None)?.report;
    assert_reported(&report, 201, MOST_NAMED_FILES);
    assert_eq!((report.encoded, blank_rows(&kit)?), (101, 201));
    Ok(())
}

#[test]
fn rows_that_no_document_holds_any_more_are_no_passages_without_a_vector() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 500);
    put_void(&kit, MOST_NUMBERLESS.saturating_add(1));
    words(&kit)?;
    for number in 0..=MOST_NUMBERLESS {
        kit.tree.remove(&format!("void/v{number:03}.txt"));
    }
    assert_eq!(words(&kit)?.removed, 101);
    let report = synced(&kit, numberless(), None)?.report;
    assert_reported(&report, 0, 0);
    assert_eq!((report.encoded, blank_rows(&kit)?), (601, 101));
    Ok(())
}

#[test]
fn a_passage_taken_over_for_a_file_that_has_gone_is_neither_counted_nor_named() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 20);
    put_void(&kit, 1);
    assert_reported(&synced(&kit, numberless(), None)?.report, 1, 1);
    put(&kit, 20, 40);
    put_copies(&kit, 1);
    synced_in_order(&kit, Arc::<Tree>::clone(&kit.tree))?;
    kit.tree.remove("copy/c000.txt");
    assert_eq!(words(&kit)?.removed, 1);
    let Synced { report, fake } = synced(&kit, numberless(), None)?;
    assert_eq!((report.meaning, report.numberless_files), (None, named(&["void/v000.txt"])));
    assert_eq!((report.encoded, fake.encoded().rows, blank_rows(&kit)?), (41, 42, 2));
    Ok(())
}

#[test]
fn a_document_that_came_back_is_counted_once_for_the_row_it_had() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 20);
    put_void(&kit, 1);
    words(&kit)?;
    kit.tree.remove("void/v000.txt");
    words(&kit)?;
    put_void(&kit, 1);
    let report = synced(&kit, numberless(), None)?.report;
    assert_reported(&report, 1, 1);
    assert_eq!((report.encoded, blank_rows(&kit)?), (21, 1));
    assert_eq!(synced(&kit, Manner::default(), None)?.report.numberless, 0);
    Ok(())
}

fn assert_told_by_the_store(kit: &Kit, back: usize) -> Tested {
    let snapshot = kit.collection.snapshot();
    let told: usize = snapshot.parts().iter().map(|part| vectorless(part).count()).sum();
    assert_eq!(told, blank_rows(kit)?, "{back} writes before the end");
    Ok(())
}

fn keep_each_state(files: &Arc<Hooked>, states: &Arc<Mutex<Vec<Arc<Memory>>>>) {
    let (hooked, kept) = (Arc::clone(files), Arc::clone(states));
    let hook = move || {
        locked(&kept).push(Arc::new(hooked.inner.faults.restarted()));
        keep_each_state(&hooked, &kept);
        Ok(())
    };
    files.arm("", 0, Box::new(hook));
}

struct Kept {
    kit: Kit,
    states: Vec<Arc<Memory>>,
}

fn states_of_a_sync() -> Result<Kept, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let kit = Kit::over(Arc::clone(&rig.files.inner), Arc::clone(&rig.tree), Arc::new(SystemClock::default()))?;
    put(&kit, 0, 3);
    put_void(&kit, 2);
    let kept = Arc::default();
    keep_each_state(&rig.files, &kept);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("m", numberless()));
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(1_000, Duration::from_millis(5)) };
    sync(&rig.pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), planned)?;
    let mut states = std::mem::take(&mut *locked(&kept));
    states.push(Arc::new(rig.files.inner.faults.restarted()));
    Ok(Kept { kit, states })
}

#[test]
fn a_store_whose_sync_was_killed_at_a_write_counts_its_passages_without_a_vector_itself() -> Tested {
    let Kept { kit, states } = states_of_a_sync()?;
    assert!(states.len() > STATES_TO_SKIP, "{}", states.len());
    for (back, state) in states.iter().rev().enumerate().step_by(STATES_TO_SKIP) {
        let after = kit.again(state)?;
        assert_told_by_the_store(&after, back)?;
        assert!(back > 0 || blank_rows(&after)? == 2, "the store as the last write left it");
        synced(&after, numberless(), None)?;
        assert_told_by_the_store(&after, back)?;
        assert_eq!((blank_rows(&after)?, vectors(&after)), (2, 5), "{back} writes before the end");
    }
    Ok(())
}
