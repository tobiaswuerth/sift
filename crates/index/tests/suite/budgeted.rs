use std::collections::BTreeSet;
use std::ops::Range;
use std::path::PathBuf;

use sift_core::num::far;
use sift_core::rows::RowSet;
use sift_index::probe::{ENTRIES, Guess, Nearby, PASSING, RESCORED, chosen, guessed, leading, ranked, reach};
use sift_index::scan::{Near, Sought, admitted, rescored};
use sift_index::vectors::{Vectors, alike, code};
use sift_store::cache::Cache;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_testkit::memory::bytes_read;
use sift_testkit::seeded::Seeded;

use crate::clustered::{clustered, topical};
use crate::rig::{Rig, Tested};
use crate::vectors::{open, unit, vectored};

const MEMBER: usize = 12;

const fn near(score: i32, cluster: u32, rows: u32) -> Nearby {
    Nearby { score, cluster, rows }
}

#[test]
fn a_search_reads_600000_entries_or_as_many_as_let_16000_rows_pass() {
    assert_eq!((ENTRIES, PASSING, RESCORED), (600_000, 16_000, 3_200));
    let asked = [
        reach(1_000, 1_000),
        reach(12_600_000, 12_600_000),
        reach(12_600_000, 6_300_000),
        reach(12_600_000, 126_000),
        reach(5, 0),
    ];
    assert_eq!(asked, [600_000, 600_000, 600_000, 1_600_000, 600_000]);
}

#[test]
fn clusters_of_all_files_are_chosen_in_one_order_until_the_budget_is_read() {
    let first = [near(90, 4, 10), near(50, 1, 10), near(10, 7, 10)];
    let second = [near(80, 2, 10), near(70, 0, 10), near(5, 3, 10)];
    let all: [&[Nearby]; 3] = [&first, &second, &[]];
    assert_eq!(chosen(&all, 25), [vec![4], vec![2, 0], vec![]]);
    assert_eq!(chosen(&all, 30), [vec![4], vec![2, 0], vec![]]);
    assert_eq!(chosen(&all, 31), [vec![4, 1], vec![2, 0], vec![]]);
    assert_eq!(chosen(&all, 0), [Vec::<u32>::new(), vec![], vec![]]);
    assert_eq!(chosen(&all, 1_000), [vec![4, 1, 7], vec![2, 0, 3], vec![]]);
}

#[test]
fn of_two_equal_centres_the_earlier_file_is_read_first() {
    let first = [near(50, 9, 10)];
    let second = [near(50, 8, 10)];
    assert_eq!(chosen(&[&first, &second], 5), [vec![9], vec![]]);
    assert_eq!(chosen(&[&second, &first], 5), [vec![8], vec![]]);
}

fn every(vectors: &Vectors) -> Range<usize> {
    0..far(u64::from(vectors.clustering().clusters))
}

struct Filed {
    rig: Rig,
    opened: Vectors,
    all: Vec<Vec<f32>>,
}

fn filed(rows: usize) -> Result<Filed, Failure> {
    let rig = Rig::new();
    let mut seeded = Seeded::new(53);
    let all = topical(&mut seeded, rows, 32);
    let opened = clustered(&rig, "filed", &all)?;
    Ok(Filed { rig, opened, all })
}

#[test]
fn a_files_clusters_are_ranked_best_first_and_cut_where_the_reach_is_met() -> Tested {
    let Filed { rig, opened, all } = filed(600)?;
    let query = all.first().ok_or("vector")?;
    let whole = ranked(rig.io(), &opened, query, &every(&opened), u64::MAX)?;
    let mut ordered = whole.clone();
    ordered.sort_by_key(|one| (std::cmp::Reverse(one.score), one.cluster));
    assert_eq!(whole, ordered);
    let clusters: BTreeSet<u32> = whole.iter().map(|one| one.cluster).collect();
    let rows: u32 = whole.iter().map(|one| one.rows).sum();
    assert_eq!((clusters.len(), rows), (whole.len(), 600));
    let mut read = 0;
    let within = whole.iter().take_while(|one| {
        let open = read < 100;
        read += one.rows;
        open
    });
    let expected: Vec<Nearby> = within.copied().collect();
    assert_eq!(ranked(rig.io(), &opened, query, &every(&opened), 100)?, expected);
    assert_eq!(ranked(rig.io(), &opened, query, &every(&opened), 0)?, []);
    Ok(())
}

fn tenants(rig: &Rig, cluster: u32) -> Result<Vec<u32>, Failure> {
    let held = rig.sections("filed", &["starts", "members"])?;
    let mut sections = held.into_iter().map(|section| section.1);
    let starts: Vec<u32> =
        sections.next().unwrap_or_default().as_chunks::<4>().0.iter().map(|four| u32::from_le_bytes(*four)).collect();
    let members = sections.next().unwrap_or_default();
    let rows = members
        .as_chunks::<MEMBER>()
        .0
        .iter()
        .map(|record| u32::from_le_bytes(record.first_chunk::<4>().copied().unwrap_or_default()));
    let from = starts.get(usize::try_from(cluster).unwrap_or(0)).copied().unwrap_or(0);
    let until = starts.get(usize::try_from(cluster).unwrap_or(0).saturating_add(1)).copied().unwrap_or(0);
    Ok(rows
        .skip(usize::try_from(from).unwrap_or(0))
        .take(usize::try_from(until.saturating_sub(from)).unwrap_or(0))
        .collect())
}

#[test]
fn only_the_rows_of_the_named_clusters_are_estimated_and_none_that_is_barred() -> Tested {
    let Filed { rig, opened, all } = filed(600)?;
    let query = all.first().ok_or("vector")?;
    let best: Vec<u32> =
        ranked(rig.io(), &opened, query, &every(&opened), u64::MAX)?.iter().take(2).map(|one| one.cluster).collect();
    let [one, other] = best.as_slice() else { return Err("two clusters".into()) };
    let mut lodged = tenants(&rig, *one)?;
    lodged.extend(tenants(&rig, *other)?);
    let barred_row = lodged.first().copied().ok_or("a row")?;
    let mut barred = RowSet::empty(600);
    barred.insert(barred_row);
    let sought = Sought { query, keep: 1_000, barred: &barred };
    let guessed = guessed(rig.io(), &opened, &sought, &best, &mut || false)?;
    let found: BTreeSet<u32> = guessed.found.iter().map(|guess| guess.row).collect();
    let expected: BTreeSet<u32> = lodged.iter().copied().filter(|row| *row != barred_row).collect();
    assert_eq!((found, guessed.whole, guessed.found.len()), (expected.clone(), true, expected.len()));
    Ok(())
}

#[test]
fn of_all_the_rows_read_the_nearest_estimates_are_the_ones_kept() -> Tested {
    let Filed { rig, opened, all } = filed(600)?;
    let query = all.get(7).ok_or("vector")?;
    let every: Vec<u32> =
        ranked(rig.io(), &opened, query, &every(&opened), u64::MAX)?.iter().map(|one| one.cluster).collect();
    let nothing = RowSet::empty(600);
    let wide = guessed(rig.io(), &opened, &Sought { query, keep: 600, barred: &nothing }, &every, &mut || false)?;
    let narrow = guessed(rig.io(), &opened, &Sought { query, keep: 5, barred: &nothing }, &every, &mut || false)?;
    let (mut every_guess, mut kept) = (wide.found, narrow.found);
    every_guess.sort_by_key(|guess| (std::cmp::Reverse(guess.nearness), guess.row));
    kept.sort_by_key(|guess| (std::cmp::Reverse(guess.nearness), guess.row));
    let nearest: Vec<u32> = every_guess.iter().take(5).map(|guess| guess.nearness).collect();
    assert_eq!(kept.iter().map(|guess| guess.nearness).collect::<Vec<u32>>(), nearest);
    assert_eq!((every_guess.len(), kept.len()), (600, 5));
    Ok(())
}

#[test]
fn a_cluster_whose_rows_are_all_barred_has_its_sign_bits_not_read() -> Tested {
    let Filed { rig, opened, all } = filed(600)?;
    let query = all.first().ok_or("vector")?;
    let best: Vec<u32> =
        ranked(rig.io(), &opened, query, &every(&opened), u64::MAX)?.iter().take(1).map(|one| one.cluster).collect();
    let mut barred = RowSet::empty(600);
    for row in tenants(&rig, best.first().copied().ok_or("a cluster")?)? {
        barred.insert(row);
    }
    let uncached = Cache::new(0);
    let io = Io { cache: &uncached, ..rig.io() };
    let nothing = RowSet::empty(600);
    let mut reads = Vec::new();
    for bar in [&nothing, &barred] {
        let before = rig.files.faults.reads();
        let found = guessed(io, &opened, &Sought { query, keep: 100, barred: bar }, &best, &mut || false)?.found;
        reads.push((rig.files.faults.reads().saturating_sub(before), found.is_empty()));
    }
    assert_eq!(reads, [(2, false), (1, true)]);
    Ok(())
}

#[test]
fn the_leaders_over_all_files_are_the_nearest_estimates_whichever_file_holds_them() {
    let first = [Guess { nearness: 9, row: 1 }, Guess { nearness: 3, row: 2 }];
    let second = [Guess { nearness: 7, row: 5 }, Guess { nearness: 9, row: 0 }];
    let all: [&[Guess]; 3] = [&first, &second, &[]];
    assert_eq!(leading(&all, 3), [vec![1], vec![0, 5], vec![]]);
    assert_eq!(leading(&all, 2), [vec![1], vec![0], vec![]]);
    assert_eq!(leading(&all, 0), [Vec::<u32>::new(), vec![], vec![]]);
    assert_eq!(leading(&all, 10), [vec![1, 2], vec![0, 5], vec![]]);
}

#[test]
fn named_rows_are_scored_by_their_codes_and_come_best_first_with_their_place_in_the_segment() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(59);
    let rows: Vec<Vec<f32>> = (0..6).map(|_| unit(&mut seeded, 16)).collect();
    let opened = open(&rig, "plain", &vectored(10, 16, &rows))?;
    let query = rows.get(4).ok_or("vector")?;
    let found = rescored(rig.io(), &opened, query, &[5, 1, 4, 1])?;
    let score = |local: usize| rows.get(local).map_or(0.0, |row| alike(query, &code(row)));
    let mut expected =
        vec![Near { row: 15, score: score(5) }, Near { row: 11, score: score(1) }, Near { row: 14, score: score(4) }];
    expected.push(Near { row: 11, score: score(1) });
    expected.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    assert_eq!((found.first().map(|near| near.row), found), (Some(14), expected));
    let outside = rescored(rig.io(), &opened, query, &[6]).map(|scored| scored.len());
    assert_eq!(outside, Err(Failure::Damaged(PathBuf::from("plain"))));
    assert_eq!(rescored(rig.io(), &opened, query, &[])?, []);
    Ok(())
}

#[test]
fn the_rows_of_a_file_that_are_not_barred_are_listed_by_their_place_in_the_file() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(61);
    let rows: Vec<Vec<f32>> = (0..6).map(|_| unit(&mut seeded, 16)).collect();
    let opened = open(&rig, "plain", &vectored(10, 16, &rows))?;
    let mut barred = RowSet::empty(20);
    for row in [3, 11, 15, 18] {
        barred.insert(row);
    }
    assert_eq!(admitted(&opened, &barred), [0, 2, 3, 4]);
    assert_eq!(admitted(&opened, &RowSet::empty(20)), [0, 1, 2, 3, 4, 5]);
    Ok(())
}

#[test]
fn a_cluster_and_a_code_of_a_large_file_are_read_in_blocks_of_4_kibibytes() -> Tested {
    let Filed { rig, opened, all } = filed(8_000)?;
    let query = all.first().ok_or("vector")?;
    let best: Vec<u32> =
        ranked(rig.io(), &opened, query, &every(&opened), u64::MAX)?.iter().take(1).map(|one| one.cluster).collect();
    let uncached = Cache::new(0);
    let io = Io { cache: &uncached, ..rig.io() };
    let nothing = RowSet::empty(8_000);
    let before = bytes_read(&rig.files.faults);
    let found = guessed(io, &opened, &Sought { query, keep: 100, barred: &nothing }, &best, &mut || false)?.found;
    let probed = bytes_read(&rig.files.faults).saturating_sub(before);
    let row = found.first().map(|guess| guess.row).ok_or("a row")?;
    rescored(io, &opened, query, &[row])?;
    let scored = bytes_read(&rig.files.faults).saturating_sub(before).saturating_sub(probed);
    assert_eq!((probed, scored), (8_192, 4_096));
    Ok(())
}
