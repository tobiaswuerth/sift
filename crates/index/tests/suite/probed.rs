use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_index::probe::nearest;
use sift_index::scan::{Near, Sought};
use sift_index::vectors::{alike, code};
use sift_store::cache::Cache;
use sift_store::files::Io;
use sift_testkit::seeded::Seeded;

use crate::clustered::{clustered, topical};
use crate::rig::{Rig, Tested};
use crate::vectors::unit;

const CENTRE_READS: u64 = 2;

fn ordered(found: &[Near]) -> Vec<u32> {
    let mut rows: Vec<u32> = found.iter().map(|near| near.row).collect();
    rows.sort_unstable();
    rows
}

#[test]
fn barred_rows_are_never_returned_by_a_probe() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(5);
    let all = topical(&mut seeded, 3_000, 128);
    let query = all.get(1_234).ok_or("a row")?.clone();
    let opened = clustered(&rig, "barred", &all)?;
    let mut barred = RowSet::empty(3_000);
    for row in (34..3_000).step_by(120) {
        barred.insert(row);
    }
    barred.insert(1_234);
    let mut reference: Vec<Near> = (0_u32..)
        .zip(&all)
        .filter(|(row, _)| !barred.contains(*row))
        .map(|(row, vector)| Near { row, score: alike(&query, &code(vector)) })
        .collect();
    reference.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    let found = nearest(rig.io(), &opened, &Sought { query: &query, keep: 10, barred: &barred }, &mut || false)?;
    assert_eq!(found.found, reference.get(..10).ok_or("ten")?);
    Ok(())
}

#[test]
fn a_probe_goes_on_past_its_budget_until_the_few_rows_that_pass_the_bar_are_all_found() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(7);
    let all: Vec<Vec<f32>> = (0..12_000).map(|_| unit(&mut seeded, 8)).collect();
    let opened = clustered(&rig, "sparse", &all)?;
    let passing: Vec<u32> = (0..12).map(|number| 997 * number + 5).collect();
    let mut barred = RowSet::empty(12_000);
    for row in (0..12_000).filter(|row| !passing.contains(row)) {
        barred.insert(row);
    }
    let query = unit(&mut seeded, 8);
    let found = nearest(rig.io(), &opened, &Sought { query: &query, keep: 20, barred: &barred }, &mut || false)?;
    assert_eq!((found.whole, ordered(&found.found)), (true, passing));
    Ok(())
}

#[test]
fn a_probe_that_may_keep_more_than_there_are_returns_every_row_that_is_not_barred() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(13);
    let all = topical(&mut seeded, 1_000, 8);
    let opened = clustered(&rig, "every", &all)?;
    let mut barred = RowSet::empty(1_000);
    for row in (0..1_000).step_by(3) {
        barred.insert(row);
    }
    let query = unit(&mut seeded, 8);
    let found = nearest(rig.io(), &opened, &Sought { query: &query, keep: 5_000, barred: &barred }, &mut || false)?;
    let unbarred: Vec<u32> = (0..1_000).filter(|row| row % 3 != 0).collect();
    assert_eq!((found.whole, ordered(&found.found)), (true, unbarred));
    Ok(())
}

#[test]
fn a_probe_that_is_late_at_once_finds_nothing_and_says_it_is_not_whole() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(17);
    let all = topical(&mut seeded, 300, 8);
    let opened = clustered(&rig, "late", &all)?;
    let nothing = RowSet::empty(300);
    let query = unit(&mut seeded, 8);
    let found = nearest(rig.io(), &opened, &Sought { query: &query, keep: 5, barred: &nothing }, &mut || true)?;
    assert_eq!((found.whole, found.found), (false, Vec::new()));
    Ok(())
}

#[test]
fn a_probe_that_turns_late_after_64_clusters_returns_what_it_read_and_says_it_is_not_whole() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(19);
    let all: Vec<Vec<f32>> = (0..12_000).map(|_| unit(&mut seeded, 8)).collect();
    let opened = clustered(&rig, "later", &all)?;
    let nothing = RowSet::empty(12_000);
    let query = unit(&mut seeded, 8);
    let mut asked = 0_u32;
    let mut late = || {
        asked += 1;
        asked > 1
    };
    let found = nearest(rig.io(), &opened, &Sought { query: &query, keep: 5, barred: &nothing }, &mut late)?;
    assert_eq!((found.whole, found.found.len(), asked), (false, 5, 2));
    Ok(())
}

#[test]
fn many_identical_vectors_are_all_filed_and_all_found() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(29);
    let twin = unit(&mut seeded, 16);
    let all: Vec<Vec<f32>> =
        (0..1_500).map(|row| if row % 3 == 1 { twin.clone() } else { unit(&mut seeded, 16) }).collect();
    let opened = clustered(&rig, "twins", &all)?;
    let nothing = RowSet::empty(thin(all.len()));
    let found = nearest(rig.io(), &opened, &Sought { query: &twin, keep: 500, barred: &nothing }, &mut || false)?;
    let twins: Vec<u32> = (0..1_500).filter(|row| row % 3 == 1).collect();
    assert_eq!((found.whole, ordered(&found.found)), (true, twins));
    Ok(())
}

#[test]
fn an_opened_file_keeps_its_centres_so_a_second_probe_reads_them_no_more() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(29);
    let all = topical(&mut seeded, 600, 32);
    let opened = clustered(&rig, "kept", &all)?;
    let nothing = RowSet::empty(600);
    let sought = Sought { query: all.first().ok_or("vector")?, keep: 5, barred: &nothing };
    let uncached = Cache::new(0);
    let io = Io { cache: &uncached, ..rig.io() };
    let before = rig.files.faults.reads();
    let first = nearest(io, &opened, &sought, &mut || false)?.found;
    let once = rig.files.faults.reads();
    let second = nearest(io, &opened, &sought, &mut || false)?.found;
    let twice = rig.files.faults.reads();
    assert_eq!(first, second);
    let saved = once.saturating_sub(before).saturating_sub(twice.saturating_sub(once));
    assert_eq!(saved, CENTRE_READS);
    Ok(())
}
