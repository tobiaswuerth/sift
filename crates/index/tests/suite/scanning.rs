use std::sync::Arc;

use sift_core::rows::RowSet;
use sift_index::probe::nearest;
use sift_index::scan::{Near, Sought, covered};
use sift_index::vectors::{Vectors, alike, code};
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::rig::{Rig, Tested};
use crate::vectors::{open, unit, vectored};

const FIRST: u32 = 10;
const ROWS: u32 = 240;
const END: u32 = 250;

struct Scanned {
    all: Vec<Vec<f32>>,
    query: Vec<f32>,
    opened: Vectors,
    barred: RowSet,
}

fn scanned(rig: &Rig) -> Result<Scanned, Failure> {
    let mut seeded = Seeded::new(8);
    let all: Vec<Vec<f32>> = (0..ROWS).map(|_| unit(&mut seeded, 64)).collect();
    let query = unit(&mut seeded, 64);
    let opened = open(rig, "scan", &vectored(FIRST, 64, &all))?;
    let mut barred = RowSet::empty(END);
    for row in (FIRST..END).step_by(7) {
        barred.insert(row);
    }
    Ok(Scanned { all, query, opened, barred })
}

#[test]
fn the_nearest_rows_are_exactly_the_best_by_code_without_the_barred_ones() -> Tested {
    let rig = Rig::new();
    let held = scanned(&rig)?;
    let mut reference: Vec<Near> = (FIRST..)
        .zip(&held.all)
        .filter(|(row, _)| !held.barred.contains(*row))
        .map(|(row, vector)| Near { row, score: alike(&held.query, &code(vector)) })
        .collect();
    reference.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    for keep in [1, 5, 40] {
        let sought = Sought { query: &held.query, keep, barred: &held.barred };
        let found = nearest(rig.io(), &held.opened, &sought, &mut || false)?;
        assert!(found.whole);
        assert_eq!(found.found, reference.get(..keep).unwrap_or_default(), "keep {keep}");
    }
    let nothing = RowSet::empty(END);
    let sought = Sought { query: &held.query, keep: 1000, barred: &nothing };
    assert_eq!(nearest(rig.io(), &held.opened, &sought, &mut || false)?.found.len(), 240);
    Ok(())
}

#[test]
fn a_scan_that_is_late_says_it_is_not_whole() -> Tested {
    let rig = Rig::new();
    let held = scanned(&rig)?;
    let sought = Sought { query: &held.query, keep: 5, barred: &held.barred };
    let none = nearest(rig.io(), &held.opened, &sought, &mut || true)?;
    assert!(!none.whole && none.found.is_empty());
    let wide: Vec<Vec<f32>> = vec![vec![1.0; 8]; 9000];
    let big = open(&rig, "big", &vectored(0, 8, &wide))?;
    let mut asked = 0;
    let mut late = || {
        asked += 1;
        asked > 1
    };
    let everything = RowSet::empty(9000);
    let part = nearest(rig.io(), &big, &Sought { query: &[1.0; 8], keep: 5, barred: &everything }, &mut late)?;
    assert!(!part.whole);
    assert_eq!(part.found.len(), 5);
    assert!(part.found.iter().all(|near| near.row < 8192));
    Ok(())
}

#[test]
fn what_the_parts_cover_runs_to_the_end_of_the_last_row() -> Tested {
    let rig = Rig::new();
    let rows = vec![vec![1.0_f32; 8]; 3];
    let low = Arc::new(open(&rig, "low", &vectored(0, 8, &rows))?);
    let high = Arc::new(open(&rig, "high", &vectored(3, 8, rows.get(..2).unwrap_or_default()))?);
    assert_eq!(covered(&[]), 0);
    assert_eq!(covered(std::slice::from_ref(&low)), 3);
    assert_eq!(covered(&[Arc::clone(&high), Arc::clone(&low)]), 5);
    assert_eq!(covered(&[low, high]), 5);
    Ok(())
}

#[test]
fn a_zero_vector_gets_an_all_zero_code_that_scores_zero() {
    let coded = code(&[0.0; 16]);
    assert_eq!(coded, [0_i8; 16]);
    assert_eq!(alike(&[0.5; 16], &coded), 0.0);
    assert_eq!(alike(&[0.0; 16], &coded), 0.0);
}
