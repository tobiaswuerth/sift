use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::num::{far, wide};
use sift_core::time::{Clock, Deadline};
use sift_fetch::fetch::STAGING;
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::hostile::{Blow, Foldered, harmed, unharmed};
use crate::supply::{ENGINE, Manner, Supplied, hexed, supplied_with};
use crate::support::{PATIENCE, Tried};

const SMALL_ENGINE: usize = 20_000;
const RUNS_UNTIL_PLACED: usize = 3;
const SEED: u64 = 0x6674_0002;
const CASES: u64 = 300;
const QUARTER: u64 = CASES / 4;
const MUCH: usize = 16 << 20;
const NO_BLOCK: u8 = 0xff;

fn small() -> Tried<Supplied> {
    let engine: Vec<u8> = b"an engine that repeats itself, ".iter().copied().cycle().take(SMALL_ENGINE).collect();
    supplied_with(&engine, |_library| {})
}

fn empty(supplied: &Supplied) -> Foldered {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&supplied.clock);
    unharmed(Memory::from(clock))
}

fn unlike(supplied: &Supplied, files: &Foldered) -> Vec<String> {
    let staging = supplied.runtimes().join(STAGING);
    let within = files.memory.faults.paths().into_iter().filter(|path| path.starts_with(supplied.runtimes()));
    let placed: Vec<PathBuf> = within.filter(|path| !path.starts_with(&staging)).collect();
    if placed.is_empty() {
        return Vec::new();
    }
    let mut faults = Vec::new();
    if placed.len() != supplied.needed.len() {
        faults.push(format!("the folder of the route holds {placed:?}"));
    }
    for path in placed {
        let whole = supplied.needed.iter().any(|needed| {
            let library = needed.library;
            let deadline = Deadline::within(supplied.clock.as_ref(), PATIENCE);
            path.ends_with(library.name)
                && files.length(&path) == Ok(library.length)
                && files.read(&path, 0, library.length, deadline).is_ok_and(|bytes| hexed(&bytes) == library.digest)
        });
        if !whole {
            faults.push(format!("{} is not what was published", path.display()));
        }
    }
    faults
}

fn settled(supplied: &Supplied, files: &Foldered) -> Vec<String> {
    let mut faults = unlike(supplied, files);
    let mut last = Err(Unfetched::Busy { label: "no run".to_owned() });
    for _ in 0..RUNS_UNTIL_PLACED {
        last = supplied.fetch_through(files);
        faults.extend(unlike(supplied, files));
        if last.is_ok() {
            break;
        }
    }
    let staging = supplied.runtimes().join(STAGING);
    let staged = files.memory.faults.paths().into_iter().filter(|path| path.starts_with(&staging)).count();
    if last.is_err() || staged > 0 {
        faults.push(format!("{staged} files stay in staging and the runs after it ended with {last:?}"));
    }
    faults
}

fn faults_of(blow_at: fn(u64) -> Blow) -> Tried<Vec<String>> {
    let supplied = small()?;
    supplied.house.turn(Manner::CutAfter(40));
    let base = empty(&supplied);
    assert!(supplied.fetch_through(&base).is_err(), "a cut fetch placed its files");
    supplied.house.turn(Manner::Honest);
    let clean = unharmed(base.memory.faults.restarted());
    let mut faults = settled(&supplied, &clean);
    for at in 0..clean.memory.faults.changes() {
        for lost in [false, true] {
            let memory = base.memory.faults.restarted();
            if lost {
                memory.faults.lose_unsettled_on_restart();
            }
            let hit = harmed(memory, blow_at(at));
            let first = supplied.fetch_through(&hit);
            let after = unharmed(hit.memory.faults.restarted());
            let told = |fault| format!("blow {at}, unsettled lost: {lost}, after {first:?}: {fault}");
            faults.extend(settled(&supplied, &after).into_iter().map(told));
        }
    }
    Ok(faults)
}

#[test]
fn a_fetch_of_libraries_killed_at_any_write_ships_none_that_is_not_whole_and_places_them_next_time() -> Tried<()> {
    assert_eq!(faults_of(Blow::Crash)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_of_libraries_refused_at_any_write_ships_none_that_is_not_whole_and_places_them_next_time() -> Tried<()> {
    assert_eq!(faults_of(Blow::Refuse)?, Vec::<String>::new());
    Ok(())
}

fn changes_of(unpacked: usize) -> Tried<u64> {
    let supplied = supplied_with(&vec![0; unpacked], |library| library.length = 1)?;
    let files = empty(&supplied);
    let refused = Unfetched::Marred { file: ENGINE.to_owned(), how: Marred::Mismatched };
    assert_eq!(supplied.fetch_through(&files), Err(refused));
    Ok(files.memory.faults.changes())
}

#[test]
fn an_archive_that_unpacks_to_more_than_its_pin_writes_no_more_for_it_however_much_it_is() -> Tried<()> {
    assert_eq!(changes_of(MUCH)?, changes_of(MUCH.div_euclid(8))?);
    Ok(())
}

#[test]
fn an_archive_that_cannot_be_unpacked_is_told_with_the_cause_and_leaves_nothing_behind() -> Tried<()> {
    let mut supplied = small()?;
    let first = far(supplied.needed.last().ok_or("a library")?.library.first);
    let house = Arc::get_mut(&mut supplied.house).ok_or("a house of its own")?;
    *house.archive.get_mut(first).ok_or("the packed engine")? = NO_BLOCK;
    let told = supplied.fetch().err().map_or_default(|refused| refused.to_string());
    assert!(told.starts_with("`engine.bin` cannot be unpacked ("), "{told}");
    assert_eq!(supplied.staged()?, Vec::<String>::new());
    Ok(())
}

struct Flip {
    at: usize,
    bit: u8,
}

fn flips(random: &mut Seeded, length: u64) -> Vec<Flip> {
    let changes = random.below(3);
    (0..changes).map(|_| Flip { at: far(random.below(length)), bit: 1_u8 << random.below(8) }).collect()
}

fn assert_hostile_archives_are_unpacked_as_published_or_refused(mut random: Seeded, cases: Range<u64>) -> Tried<()> {
    let length = wide(small()?.house.archive.len());
    let drawn: Vec<Vec<Flip>> = (0..CASES).map(|_| flips(&mut random, length)).collect();
    let mut faults = Vec::new();
    let mut placed = 0_u64;
    let many = cases.end.saturating_sub(cases.start);
    for (case, flipped) in (0..).zip(drawn).filter(|(case, _)| cases.contains(case)) {
        let mut supplied = small()?;
        let archive = &mut Arc::get_mut(&mut supplied.house).ok_or("a house of its own")?.archive;
        for Flip { at, bit } in flipped {
            archive.iter_mut().skip(at).take(1).for_each(|byte| *byte ^= bit);
        }
        let files = empty(&supplied);
        placed = placed.saturating_add(u64::from(supplied.fetch_through(&files).is_ok()));
        faults.extend(unlike(&supplied, &files).into_iter().map(|fault| format!("case {case}: {fault}")));
    }
    assert_eq!(faults, Vec::<String>::new());
    assert!(placed > many / 4 && placed < many, "{placed} of {many} cases were placed");
    Ok(())
}

#[test]
fn hostile_archives_are_unpacked_as_published_or_refused() -> Tried<()> {
    assert_hostile_archives_are_unpacked_as_published_or_refused(Seeded::new(SEED), 0..QUARTER)
}

#[test]
fn the_second_quarter_of_hostile_archives_is_unpacked_as_published_or_refused() -> Tried<()> {
    assert_hostile_archives_are_unpacked_as_published_or_refused(Seeded::new(SEED), QUARTER..2 * QUARTER)
}

#[test]
fn the_third_quarter_of_hostile_archives_is_unpacked_as_published_or_refused() -> Tried<()> {
    assert_hostile_archives_are_unpacked_as_published_or_refused(Seeded::new(SEED), 2 * QUARTER..3 * QUARTER)
}

#[test]
fn the_last_quarter_of_hostile_archives_is_unpacked_as_published_or_refused() -> Tried<()> {
    assert_hostile_archives_are_unpacked_as_published_or_refused(Seeded::new(SEED), 3 * QUARTER..CASES)
}
