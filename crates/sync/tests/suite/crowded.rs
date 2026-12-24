use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sift_index::vectors::Extent;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;
use sift_store::manifest::Attached;
use sift_sync::{Heard, watched};
use sift_testkit::tree::Tree;

use crate::nested::Tested;
use crate::observed::{EVERY, Observed, wait};
use crate::rig::{WIDTH, craft, placed};
use crate::support::{plan, tag};

const TEXTS: &str = ".text";
const STANDING: u64 = 3;
const COUNTED: u64 = 12;

fn assert_merges_at_once(live: usize, threads: usize, expected: u64) -> Tested {
    let observed = Observed::watching(TEXTS)?;
    (0..live).try_for_each(|number| craft(&observed.kit.collection, &[tag(number)]).map(drop))?;
    assert_at_once(&observed, threads, expected)
}

fn assert_at_once(observed: &Observed, threads: usize, expected: u64) -> Tested {
    let Observed { kit, published } = observed;
    published.stalled.store(true, Ordering::SeqCst);
    let (rounds, at_once) = (AtomicU64::default(), AtomicU64::default());
    let hear = |heard: Heard| {
        let Heard::Stages(_) = heard else { return };
        match rounds.fetch_add(1, Ordering::SeqCst) {
            STANDING => wait(published, || published.begun.load(Ordering::SeqCst) >= expected),
            COUNTED => {
                at_once.store(published.begun.load(Ordering::SeqCst), Ordering::SeqCst);
                published.stalled.store(false, Ordering::SeqCst);
            }
            _ => {}
        }
    };
    let pool = Pool::start(threads, Arc::clone(&kit.clock))?;
    watched(&pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan(16, EVERY), &hear)?;
    pool.close()?;
    assert_eq!((at_once.into_inner(), published.overdue.load(Ordering::SeqCst)), (expected, 0));
    Ok(())
}

#[test]
fn two_merges_run_at_once_while_no_more_than_32_segments_live() -> Tested {
    assert_merges_at_once(32, 24, 2)
}

#[test]
fn a_third_merge_runs_beside_the_two_from_40_live_segments() -> Tested {
    assert_merges_at_once(39, 24, 2)?;
    assert_merges_at_once(40, 24, 3)
}

#[test]
fn six_merges_run_at_once_at_most_however_many_segments_live() -> Tested {
    assert_merges_at_once(64, 40, 6)?;
    assert_merges_at_once(96, 40, 6)
}

#[test]
fn a_quarter_of_the_threads_merges_at_most_and_two_on_a_small_machine() -> Tested {
    assert_merges_at_once(64, 12, 3)?;
    assert_merges_at_once(64, 4, 2)
}

#[test]
fn joins_of_vector_files_leave_the_places_of_a_crowd_to_merges() -> Tested {
    let observed = Observed::new()?;
    let collection = &observed.kit.collection;
    for number in 0..64 {
        let texts: Vec<String> = (0..8).map(|row| tag(number * 8 + row)).collect();
        craft(collection, &texts)?;
    }
    let turn = collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    for (segment, rules) in manifest.segments.iter_mut().zip(1..) {
        let row = |first| placed(collection, segment.id, Extent { first, rows: 1, width: WIDTH });
        segment.parts = (0..8).map(row).collect::<Result<Vec<Attached>, Failure>>()?;
        segment.rules = rules;
    }
    turn.publish(manifest)?;
    assert_at_once(&observed, 24, 2)
}
