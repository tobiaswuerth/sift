use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Clock;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::merge::merges;
use sift_sync::source::Source;
use sift_sync::{Heard, Plan, watched};
use sift_testkit::gated::Gated;
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::spaced::Spaced;
use sift_testkit::tree::Tree;

use crate::observed::{EVERY, Observed};
use crate::rig::{ROOM, Rig, craft};
use crate::support::{plan, put, rows, run, segments, tag};

type Tested = Result<(), Box<dyn Error>>;

const TEXTS: &str = ".text";
const ROUNDS: u64 = 12;
const HELD: &str = "held.txt";

pub(crate) fn spaced() -> Result<Kit, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    let tree = Arc::new(Tree::default());
    let storage: Arc<dyn Files> = Arc::new(Spaced { inner: Arc::clone(&files) });
    let collection = Arc::new(Collection::open(storage, Arc::clone(&clock), Path::new("store"), Arc::new(Alone))?);
    let pool = Pool::start(4, Arc::clone(&clock))?;
    Ok(Kit { files, tree, clock, pool, collection, converter: None })
}

pub(crate) fn space(kit: &Kit, bytes: u64) {
    sift_testkit::memory::set_free(&kit.files.faults, bytes);
}

#[test]
fn a_merge_with_room_runs_and_reports_no_waiting() -> Tested {
    let kit = spaced()?;
    space(&kit, 1 << 40);
    put(&kit, 0, 24);
    let report = kit.sync()?;
    assert_eq!((segments(&kit), rows(&kit)), (1, 24));
    assert_eq!(report.waiting, None);
    Ok(())
}

#[test]
fn a_merge_without_room_waits_and_the_next_sync_merges_once_space_returns() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 24);
    let report = kit.sync()?;
    assert_eq!(segments(&kit), 8);
    let waiting = report.waiting.ok_or("the report says a merge waits")?;
    assert_eq!(waiting.free, 0);
    assert!(waiting.needed > 0);
    let said = waiting.to_string();
    assert!(said.contains("merge waits for space"), "{said}");
    assert!(said.contains(&waiting.needed.to_string()), "{said}");
    assert_eq!(kit.search("ferry", 100_000)?.hits.len(), 24);
    let paths = kit.files.faults.paths();
    let again = kit.sync()?;
    assert_eq!(segments(&kit), 8);
    assert_eq!(kit.files.faults.paths(), paths);
    assert_eq!(again.waiting, Some(waiting.clone()));
    space(&kit, waiting.needed);
    let short = kit.sync()?;
    assert_eq!(segments(&kit), 8);
    assert_eq!(short.waiting, Some(sift_sync::Shortfall { free: waiting.needed, needed: waiting.needed }));
    space(&kit, waiting.needed.saturating_add(1));
    let merged = kit.sync()?;
    assert_eq!((segments(&kit), rows(&kit)), (1, 24));
    assert_eq!(merged.waiting, None);
    assert_eq!(kit.search("ferry", 100_000)?.hits.len(), 24);
    Ok(())
}

#[test]
fn a_standalone_merge_waits_for_space_too() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 24);
    let report = kit.sync()?;
    let waiting = report.waiting.ok_or("the merge waits")?;
    let paths = kit.files.faults.paths();
    assert_eq!(merges(&kit.collection)?, 0);
    assert_eq!(kit.files.faults.paths(), paths);
    space(&kit, waiting.needed.saturating_add(1));
    assert_eq!(merges(&kit.collection)?, 1);
    assert_eq!((segments(&kit), rows(&kit)), (1, 24));
    Ok(())
}

#[test]
fn a_sync_that_cannot_merge_publishes_over_64_segments_and_says_what_waits() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 400);
    let report = run(&kit, Plan { segment_bytes: 1, ..plan(3, Duration::from_secs(60)) })?;
    assert_eq!((report.added, report.passages, segments(&kit)), (400, 400, 400));
    assert_eq!(report.waiting.map(|waiting| waiting.free), Some(0));
    assert_eq!(kit.collection.snapshot().manifest().documents, 400);
    Ok(())
}

#[test]
fn merges_at_once_need_the_space_of_all_and_one_that_only_waits_its_turn_is_not_reported() -> Tested {
    let observed = Observed::watching(TEXTS)?;
    let Observed { kit, published } = &observed;
    (0..16).try_for_each(|number| craft(&kit.collection, &[tag(number)]).map(drop))?;
    space(kit, 0);
    let alone = run(kit, plan(16, EVERY))?.waiting.ok_or("a merge waits")?.needed;
    space(kit, alone.saturating_add(alone / 2));
    published.stalled.store(true, Ordering::SeqCst);
    let (rounds, at_once) = (AtomicU64::default(), AtomicU64::default());
    let hear = |heard: Heard| {
        let Heard::Stages(_) = heard else { return };
        if rounds.fetch_add(1, Ordering::SeqCst) == ROUNDS {
            at_once.store(published.begun.load(Ordering::SeqCst), Ordering::SeqCst);
            published.stalled.store(false, Ordering::SeqCst);
        }
    };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan(16, EVERY), &hear)?;
    assert_eq!((at_once.into_inner(), report.waiting, segments(kit)), (1, None, 2));
    Ok(())
}

#[test]
fn a_merge_needs_what_it_rewrites_and_a_tenth_of_it() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 24);
    let needed = kit.sync()?.waiting.ok_or("the merge waits")?.needed;
    let snapshot = kit.collection.snapshot();
    let rewritten: u64 = snapshot.manifest().segments.iter().map(|held| held.text.length + held.lex.length).sum();
    assert_eq!(needed, rewritten + rewritten / 10);
    Ok(())
}

fn wide_note(number: usize, words: usize) -> String {
    let spelled: Vec<String> = (0..words).map(|word| tag(number.saturating_mul(1_000).saturating_add(word))).collect();
    format!("ferry {}", spelled.join(" "))
}

#[test]
fn a_merge_that_waits_for_space_keeps_no_smaller_one_from_running() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    (0..40).for_each(|number| kit.tree.put(&format!("wide/{number}.txt"), &wide_note(number, 150)));
    run(&kit, plan(100, Duration::from_secs(60)))?;
    (0..20).for_each(|number| kit.tree.remove(&format!("wide/{number}.txt")));
    put(&kit, 0, 8);
    let waiting = run(&kit, plan(1, Duration::from_secs(60)))?.waiting.ok_or("the wasteful segment waits")?;
    assert_eq!(segments(&kit), 9);
    space(&kit, waiting.needed);
    let report = run(&kit, plan(1, Duration::from_secs(60)))?;
    assert_eq!((segments(&kit), rows(&kit)), (2, 48));
    assert_eq!(report.waiting.map(|told| told.needed), Some(waiting.needed));
    Ok(())
}

#[test]
fn a_merge_that_found_its_space_during_the_sync_is_not_reported_as_waiting() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 24);
    kit.sync()?;
    kit.tree.put(HELD, "a last cargo");
    let gated = Arc::new(Gated::holding(Arc::clone(&kit.tree), HELD));
    let looks = AtomicU64::default();
    let hear = |heard: Heard| {
        let Heard::Stages(_) = heard else { return };
        match looks.fetch_add(1, Ordering::SeqCst) {
            ROUNDS => space(&kit, 1 << 40),
            looked if looked > ROUNDS && segments(&kit) < 8 => gated.open(),
            _ => {}
        }
    };
    let source: Arc<dyn Source> = Arc::<Gated>::clone(&gated);
    let report = watched(&kit.pool, &kit.collection, source, plan(3, EVERY), &hear)?;
    assert_eq!((report.waiting, segments(&kit), rows(&kit)), (None, 2, 25));
    Ok(())
}

#[test]
fn a_sync_ends_though_the_free_space_cannot_be_told_while_a_merge_is_chosen() -> Tested {
    let rig = Rig::new()?;
    (0..8).try_for_each(|number| rig.craft(&[tag(number)]).map(drop))?;
    let refusal = Failure::Refused { path: "store".into(), reason: "its free space cannot be told".to_owned() };
    let told = refusal.clone();
    rig.files.arm(ROOM, 1, Box::new(move || Err(told)));
    rig.tree.put("new.txt", "a new cargo");
    assert_eq!(rig.sync(3).err(), Some(refusal));
    Ok(())
}

#[test]
fn a_merge_whose_space_is_gone_as_it_begins_is_reported_as_waiting() -> Tested {
    let rig = Rig::new()?;
    (0..8).try_for_each(|number| rig.craft(&[tag(number)]).map(drop))?;
    let files = Arc::clone(&rig.files);
    rig.files.arm(
        ROOM,
        2,
        Box::new(move || {
            files.free.store(0, Ordering::SeqCst);
            Ok(())
        }),
    );
    rig.tree.put("new.txt", "a new cargo");
    let report = rig.sync(3)?;
    assert_eq!(report.waiting.map(|waiting| waiting.free), Some(0));
    assert_eq!(rig.collection.snapshot().parts().len(), 9);
    Ok(())
}

#[test]
fn over_64_segments_two_are_merged_where_there_is_no_room_for_eight() -> Tested {
    let kit = spaced()?;
    (0..66).try_for_each(|number| craft(&kit.collection, &[tag(number)]).map(drop))?;
    space(&kit, 0);
    let eight = run(&kit, plan(1, Duration::from_secs(60)))?.waiting.ok_or("a merge waits")?.needed;
    assert_eq!(segments(&kit), 66);
    space(&kit, eight / 2);
    let report = run(&kit, plan(1, Duration::from_secs(60)))?;
    assert_eq!((segments(&kit), rows(&kit)), (64, 66));
    assert!(report.waiting.is_some_and(|waiting| waiting.needed > eight / 2), "eight still wait");
    Ok(())
}
