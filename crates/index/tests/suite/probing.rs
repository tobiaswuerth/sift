use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_index::probe::nearest;
use sift_index::scan::{Near, Sought};
use sift_index::vectors::{alike, bits, code};
use sift_testkit::seeded::Seeded;

use crate::rig::{Rig, Tested};
use crate::vectors::{open, unit, vectored};

const PROBES: usize = 256;
const WIDEN: usize = 8;
const ROWS: usize = 1000;

#[test]
fn the_probes_are_the_most_alike_by_signs_and_the_last_of_them_still_counts() -> Tested {
    let rig = Rig::new();
    let query = vec![1.0_f32; 8];
    let good = [1.0_f32, 1.0, 1.0, 1.0, 1.0, 1.0, 0.01, 0.01];
    let mediocre = [1.0_f32, 1.0, 1.0, 1.0, 0.01, 0.01, 0.01, 0.01];
    let rows: Vec<Vec<f32>> =
        (0..300).map(|place| if place == PROBES - 1 { good.to_vec() } else { mediocre.to_vec() }).collect();
    let opened = open(&rig, "graded", &vectored(0, 8, &rows))?;
    let barred = RowSet::empty(300);
    let sought = Sought { query: &query, keep: 1, barred: &barred };
    let found = nearest(rig.io(), &opened, &sought, &mut || false)?;
    assert_eq!(found.found, [Near { row: thin(PROBES - 1), score: alike(&query, &code(&good)) }]);
    Ok(())
}

fn hamming(one: &[f32], other: &[f32]) -> u32 {
    bits(one).iter().zip(bits(other)).map(|(left, right)| (left ^ right).count_ones()).sum()
}

fn expected(query: &[f32], rows: &[Vec<f32>], keep: usize) -> Vec<Near> {
    let mut order: Vec<(u32, usize)> =
        rows.iter().enumerate().map(|(place, row)| (hamming(query, row), place)).collect();
    order.sort_unstable();
    let probes = keep.saturating_mul(WIDEN).max(PROBES);
    let mut found: Vec<Near> = order
        .into_iter()
        .take(probes)
        .filter_map(|(_, place)| {
            let row = rows.get(place)?;
            Some(Near { row: thin(place), score: alike(query, &code(row)) })
        })
        .collect();
    found.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    found.truncate(keep);
    found
}

#[test]
fn the_nearest_rows_are_the_best_of_the_probes_whatever_the_width_of_the_vectors() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(41);
    for width in [20_usize, 64] {
        let rows: Vec<Vec<f32>> = (0..ROWS).map(|_| unit(&mut seeded, width)).collect();
        let query = unit(&mut seeded, width);
        let opened = open(&rig, &format!("wide-{width}"), &vectored(0, thin(width), &rows))?;
        let barred = RowSet::empty(thin(ROWS));
        for keep in [1, 40] {
            let sought = Sought { query: &query, keep, barred: &barred };
            let found = nearest(rig.io(), &opened, &sought, &mut || false)?;
            assert_eq!(found.found, expected(&query, &rows, keep), "width {width}, keep {keep}");
        }
    }
    Ok(())
}
