use std::sync::Arc;
use std::time::Duration;

use sift_convert::{ConvertFault, Converter, MOST_LEFT_OUT};
use sift_proto::readout::Readout;
use sift_sched::pool::Pool;
use sift_store::catalog::{Entry, State};
use sift_sync::report::{LongFile, MOST_NAMED, Skipped};
use sift_sync::{Plan, sync};
use sift_testkit::clock::until;
use sift_testkit::converter::{ConverterFake, change, nest, pass, stop_on, turn_after};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::halfway::{Halting, documents, holds, listed_in_time};
use crate::nested::{INSIDE_TWICE, NOT_TEXT, Tested, inner, outer, pack, raw, refused, rig, skipped};
use crate::refused::reopened;
use crate::support::{plan, tag};

const UNREACHED: &str = "the convert worker could not be reached";
const DAMAGED: &str = "the picture is damaged";

fn numbered(count: usize) -> Vec<Readout> {
    let files = (1..=count).map(|number| inner(&format!("{number}.md"), &format!("basalt {}", tag(number))));
    std::iter::once(outer("granite outer")).chain(files).collect()
}

fn names(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

fn long(path: &str, turns: u64) -> LongFile {
    LongFile { path: path.to_owned(), turns }
}

fn assert_all_found(kit: &Kit, count: usize) -> Tested {
    for number in 1..=count {
        assert_eq!(kit.found(&tag(number))?, [format!("kit/pack.aa#{number}.md:1-1")]);
    }
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    Ok(())
}

#[test]
fn an_archive_is_read_whole_in_three_turns_and_other_files_are_read_between_them() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 9);
    pack(&fake, &kit, numbered(25));
    kit.tree.put("quay.aa", "marble quay");
    kit.tree.put("raft.aa", "quartz raft");
    fake.hold();
    let pool = Pool::start(3, Arc::clone(&kit.clock))?;
    let converter: Arc<dyn Converter> = Arc::<ConverterFake>::clone(&fake);
    let planned = Plan { converter: Some(converter), rooms: [9; 6], ..plan(3, Duration::from_secs(60)) };
    let (collection, tree) = (Arc::clone(&kit.collection), Arc::<Tree>::clone(&kit.tree));
    let running = std::thread::spawn(move || {
        let report = sync(&pool, &collection, tree, planned);
        pool.close().map(|()| report)
    });
    until(|| fake.calls().len() == 3 || running.is_finished());
    fake.release();
    let report = running.join().map_err(|_panicked| "the sync panicked")???;
    assert_eq!((report.added, report.failures, report.long_files), (28, 0, vec![long("pack.aa", 3)]));
    let mut calls = fake.calls();
    let later = calls.split_off(3);
    calls.sort_unstable();
    assert_eq!((calls, later), (names(&["pack.aa", "quay.aa", "raft.aa"]), names(&["pack.aa", "pack.aa"])));
    assert_all_found(&kit, 25)?;
    assert_eq!((kit.found("marble")?.len(), kit.found("quartz")?.len()), (1, 1));
    let again = kit.sync()?;
    assert_eq!((again.added, again.changed, again.removed, again.unchanged), (0, 0, 0, 28));
    assert_eq!((fake.calls().len(), again.long_files), (5, Vec::new()));
    Ok(())
}

#[test]
fn an_archive_read_in_one_turn_is_not_named_as_long() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 9);
    pack(&fake, &kit, numbered(9));
    let report = kit.sync()?;
    assert_eq!((report.added, report.long_files, fake.calls().len()), (10, Vec::new(), 1));
    Ok(())
}

#[test]
fn files_that_hang_among_slow_ones_cost_a_call_each_and_every_other_is_found() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 5);
    pack(&fake, &kit, numbered(40));
    let hanging: Vec<usize> = (1..=MOST_LEFT_OUT).map(|number| number * 5).collect();
    let late = ConvertFault::Late(Duration::from_secs(30));
    for number in &hanging {
        stop_on(&fake, &format!("{number}.md"), late.clone());
    }
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures, fake.calls().len()), (33, 8, 9));
    for number in 1..=40 {
        let found = usize::from(!hanging.contains(&number));
        assert_eq!(kit.found(&tag(number))?.len(), found, "{number}");
    }
    Ok(())
}

fn killed(
    fake: &Arc<ConverterFake>,
    kit: &Kit,
    planned: Plan,
    halt: impl Fn(&str) + Send + Sync + 'static,
) -> Tested<Kit> {
    let halting = Halting { fake: Arc::clone(fake), halt: Box::new(halt) };
    let pool = Pool::start(2, Arc::clone(&kit.clock))?;
    let planned = Plan { converter: Some(Arc::new(halting)), ..planned };
    let ended = sync(&pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned);
    pool.close()?;
    let Err(_broken) = ended else { return Err("the sync was not broken off".into()) };
    reopened(kit, &Arc::new(kit.files.faults.restarted()))
}

#[test]
fn an_archive_whose_sync_is_killed_in_its_second_turn_keeps_the_first_and_is_read_whole_by_the_next() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 9);
    pack(&fake, &kit, numbered(25));
    let (files, collection, read) = (Arc::clone(&kit.files), Arc::clone(&kit.collection), Arc::clone(&fake));
    let after = killed(&fake, &kit, plan(1, Duration::from_millis(1)), move |_: &str| {
        if read.calls().len() == 1 {
            listed_in_time(&collection, "pack.aa#1.md");
            files.faults.crash_at(files.faults.changes());
        }
    })?;
    assert_eq!((holds(&after.collection, "pack.aa#1.md"), holds(&after.collection, "pack.aa")), (true, false));
    assert_eq!(after.found(&tag(1))?, ["kit/pack.aa#1.md:1-1"]);
    let report = after.sync()?;
    assert_eq!((report.failures, report.long_files), (0, vec![long("pack.aa", 3)]));
    assert_all_found(&after, 25)?;
    assert_eq!(after.sync()?.long_files, []);
    Ok(())
}

#[test]
fn an_archive_listed_before_a_text_of_its_first_turn_is_kept_is_read_again_after_a_kill() -> Tested {
    let (fake, kit) = rig()?;
    nest(&fake, "first.aa", vec![outer("granite outer"), inner("known.md", "slate known")]);
    kit.tree.put("first.aa", "the same bytes");
    kit.sync()?;
    turn_after(&fake, 1);
    nest(&fake, "next.aa", vec![outer("granite outer"), inner("1.md", "basalt one"), inner("2.md", "slate known")]);
    nest(&fake, "tail.aa", vec![outer("granite outer")]);
    for path in ["next.aa", "tail.aa"] {
        kit.tree.put(path, "the same bytes");
    }
    let (files, collection) = (Arc::clone(&kit.files), Arc::clone(&kit.collection));
    let after = killed(&fake, &kit, plan(1_000, Duration::from_millis(1)), move |name| {
        if name == "tail.aa" {
            listed_in_time(&collection, "next.aa");
            files.faults.crash_at(files.faults.changes());
        }
    })?;
    assert_eq!((holds(&after.collection, "next.aa"), holds(&after.collection, "next.aa#1.md")), (true, false));
    after.sync()?;
    assert_eq!(after.found("basalt")?, ["kit/next.aa#1.md:1-1"]);
    Ok(())
}

#[test]
fn an_archive_of_many_turns_killed_at_any_write_is_completed_by_the_next_sync() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 2);
    pack(&fake, &kit, vec![outer("granite outer"), inner("gone.md", "slate gone"), refused("2.md", DAMAGED)]);
    kit.sync()?;
    pack(&fake, &kit, numbered(5));
    kit.tree.touch("pack.aa");
    let fresh = reopened(&kit, &Arc::new(Memory::from(Arc::clone(&kit.clock))))?;
    fresh.sync()?;
    let expected: Vec<Entry> = documents(&fresh)?;
    let mut crash = 0;
    loop {
        let files = Arc::new(kit.files.faults.restarted());
        files.faults.crash_at(files.faults.changes().saturating_add(crash));
        drop(reopened(&kit, &files)?.synced(Duration::from_millis(1)));
        let after = reopened(&kit, &Arc::new(files.faults.restarted()))?;
        after.sync()?;
        assert_eq!(documents(&after)?, expected, "killed at write {crash}");
        assert_all_found(&after, 5)?;
        if !files.faults.crashed() {
            break;
        }
        crash += 1;
    }
    assert!(crash > 5, "only {crash} writes were killed");
    Ok(())
}

pub(crate) fn state_of(kit: &Kit, path: &str) -> Tested<State> {
    let entry = kit.collection.snapshot().catalog().get(kit.collection.working(), path)?.ok_or("a row")?;
    Ok(entry.state)
}

#[test]
fn a_bad_file_inside_costs_no_good_file_of_the_same_name() -> Tested {
    let good = || inner("same.txt", "basalt good");
    let cases = [(refused("same.txt", DAMAGED), DAMAGED), (raw("same.txt", &[0xc3, 0x28, 0xff, 0x00, 0xfe]), NOT_TEXT)];
    for (bad, reason) in cases {
        for files_a_turn in [1, 9] {
            let (fake, kit) = rig()?;
            turn_after(&fake, files_a_turn);
            pack(&fake, &kit, vec![outer("granite outer"), bad.clone(), good()]);
            let report = kit.sync()?;
            assert_eq!((report.added, report.failed), (2, vec![skipped("pack.aa#same.txt", reason)]));
            assert_eq!(kit.found("basalt")?, ["kit/pack.aa#same.txt:1-1"]);
            assert_eq!((kit.sync()?.unchanged, kit.found("basalt")?.len()), (2, 1));
        }
    }
    Ok(())
}

#[test]
fn a_bad_file_behind_a_good_one_of_the_same_name_is_named_with_its_own_reason() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 1);
    let held = [inner("same.txt", "basalt good"), refused("same.txt", DAMAGED), inner("same.txt", "quartz twin")];
    pack(&fake, &kit, std::iter::once(outer("granite outer")).chain(held).collect());
    let report = kit.sync()?;
    let expected = [skipped("pack.aa#same.txt", INSIDE_TWICE), skipped("pack.aa#same.txt", DAMAGED)];
    assert_eq!((report.added, report.failed.as_slice()), (2, expected.as_slice()));
    assert_eq!((kit.found("basalt")?.len(), kit.found("quartz")?.len()), (1, 0));
    Ok(())
}

#[test]
fn an_archive_that_is_refused_midway_keeps_what_was_read_and_names_the_rest() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, numbered(4));
    kit.sync()?;
    stop_on(&fake, "3.md", ConvertFault::Refused("the archive is damaged".to_owned()));
    kit.tree.touch("pack.aa");
    let report = kit.sync()?;
    assert_eq!((report.removed, report.failed), (2, vec![skipped("pack.aa", "the archive is damaged")]));
    let found = |number| -> Tested<usize> { Ok(kit.found(&tag(number))?.len()) };
    assert_eq!([kit.found("granite")?.len(), found(1)?, found(2)?, found(3)?, found(4)?], [1, 1, 1, 0, 0]);
    let calls = fake.calls().len();
    let again = kit.sync()?;
    assert_eq!((again.failed, fake.calls().len()), (vec![skipped("pack.aa", "the archive is damaged")], calls));
    Ok(())
}

#[test]
fn an_archive_whose_worker_is_out_of_reach_midway_loses_nothing_and_is_read_again() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, numbered(4));
    kit.sync()?;
    let mut newer = numbered(5);
    newer.retain(|readout| readout.name != "1.md");
    nest(&fake, "pack.aa", newer);
    stop_on(&fake, "3.md", ConvertFault::Unreachable(UNREACHED.to_owned()));
    kit.tree.touch("pack.aa");
    let report = kit.sync()?;
    assert_eq!((report.removed, report.failed), (0, vec![skipped("pack.aa", UNREACHED)]));
    for number in 1..=4 {
        assert_eq!(kit.found(&tag(number))?.len(), 1, "{number}");
    }
    pass(&fake, "3.md");
    let next = kit.sync()?;
    assert_eq!((next.added, next.removed, next.failures), (1, 1, 0));
    assert_eq!((kit.found(&tag(1))?.len(), kit.found(&tag(5))?.len()), (0, 1));
    assert!(matches!(state_of(&kit, "pack.aa")?, State::Unfolded { size, .. } if size < u64::MAX));
    Ok(())
}

#[test]
fn an_archive_read_in_turns_by_a_newer_converter_keeps_every_document() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 2);
    pack(&fake, &kit, numbered(5));
    kit.sync()?;
    change(&fake, "aa", 2);
    let report = kit.sync()?;
    assert_eq!((report.added, report.removed, report.long_files), (0, 0, vec![long("pack.aa", 3)]));
    assert_all_found(&kit, 5)?;
    let calls = fake.calls().len();
    kit.sync()?;
    assert_eq!(fake.calls().len(), calls);
    Ok(())
}

#[test]
fn the_long_files_that_are_named_are_the_first_by_their_path() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 1);
    let paths: Vec<String> = (0..=MOST_NAMED).map(|number| format!("{number:03}.aa")).collect();
    for path in paths.iter().rev() {
        nest(&fake, path, vec![outer(path), inner("a.md", path), inner("b.md", path)]);
        kit.tree.put(path, path);
    }
    let expected: Vec<LongFile> = paths.iter().take(MOST_NAMED).map(|path| long(path, 2)).collect();
    assert_eq!(kit.sync()?.long_files, expected);
    Ok(())
}

#[test]
fn an_archive_whose_first_turns_gave_only_files_left_out_is_named_for_each() -> Tested {
    let (fake, kit) = rig()?;
    turn_after(&fake, 1);
    pack(&fake, &kit, vec![outer("granite outer"), inner("a", "slate"), inner("b", "slate"), inner("c", "marble c")]);
    let ended = ConvertFault::Ended("the convert worker ended".to_owned());
    stop_on(&fake, "a", ended.clone());
    stop_on(&fake, "b", ended);
    let named = |name: &str| skipped(&format!("pack.aa#{name}"), "the convert worker ended");
    let failed: Vec<Skipped> = ["a", "b"].into_iter().map(named).collect();
    assert_eq!((kit.sync()?.failed, kit.found("marble")?.len()), (failed, 1));
    Ok(())
}
