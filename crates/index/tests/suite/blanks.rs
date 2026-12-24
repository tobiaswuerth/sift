use std::path::Path;

use sift_core::num::{at, thin};
use sift_core::rows::RowSet;
use sift_index::probe::ranked;
use sift_index::scan::{Near, Sought, covered, probes, rescored};
use sift_index::stream::Allowance;
use sift_index::vectors::{Extent, Vectors, alike, bits, code};
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::clustered::{Laid, clustered, laid, topical};
use crate::rig::{Rig, Tested, nearest};
use crate::vectors::{open, signs, unit, vectored};

const WIDTH: usize = 16;
const EVERY: u64 = 1 << 40;
const FAINT: f32 = 0.003;

fn blank(width: usize) -> Vec<f32> {
    vec![0.0; width]
}

fn best_of(sound: &[Near], keep: usize) -> Vec<Near> {
    let mut best = sound.to_vec();
    best.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    best.truncate(keep);
    best
}

fn scored(all: &[Vec<f32>], query: &[f32]) -> Vec<Near> {
    let sound = (0_u32..).zip(all).filter(|(_, vector)| vector.iter().any(|value| *value != 0.0));
    sound.map(|(row, vector)| Near { row, score: alike(query, &code(vector)) }).collect()
}

fn found(rig: &Rig, opened: &Vectors, query: &[f32], keep: usize) -> Result<Vec<Near>, Failure> {
    let nothing = RowSet::empty(opened.rows());
    let near = nearest(rig.io(), opened, &Sought { query, keep, barred: &nothing }, &mut || false)?;
    assert!(near.whole);
    Ok(near.found)
}

#[test]
fn rows_of_zeros_take_no_place_of_a_scan_from_rows_unlike_the_question() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(41);
    let query: Vec<f32> = (0..64).map(|place| if place == 0 { 0.9 } else { -0.05 }).collect();
    let mut all = vec![blank(64); 9_000];
    for row in [3, 700, 5_000, 8_500, 8_999] {
        *all.get_mut(row).ok_or("a row")? = unit(&mut seeded, 64);
    }
    *all.get_mut(4_000).ok_or("a row")? = vec![-0.125; 64];
    *all.get_mut(4_001).ok_or("a row")? = query.iter().map(|value| -value).collect();
    let opened = open(&rig, "plain", &vectored(0, 64, &all))?;
    let sound = scored(&all, &query);
    assert_eq!((sound.len(), sound.iter().any(|near| near.score < 0.0)), (7, true));
    for keep in [2, 7, 5_000] {
        assert_eq!(found(&rig, &opened, &query, keep)?, best_of(&sound, keep), "keep {keep}");
    }
    Ok(())
}

#[test]
fn a_clustered_file_yields_every_sound_row_and_never_a_row_of_zeros() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(42);
    let mut all = topical(&mut seeded, 3_000, WIDTH);
    for vector in all.iter_mut().step_by(3) {
        *vector = blank(WIDTH);
    }
    let query = unit(&mut seeded, WIDTH);
    let opened = clustered(&rig, "clustered", &all)?;
    let sound = scored(&all, &query);
    assert_eq!((sound.len(), sound.iter().any(|near| near.score < 0.0)), (2_000, true));
    assert_eq!(found(&rig, &opened, &query, 3_000)?, best_of(&sound, 3_000));
    Ok(())
}

struct Halves {
    sound: Vec<u8>,
    whole: Vec<u8>,
}

fn halves(rig: &Rig, tag: &str) -> Result<Halves, Failure> {
    let read = |name: &str| Ok(rig.sections(name, &[tag])?.into_iter().flat_map(|held| held.1).collect::<Vec<u8>>());
    Ok(Halves { sound: read("sound")?, whole: read("whole")? })
}

#[test]
fn rows_of_zeros_lie_in_clusters_of_their_own_that_no_ranking_names() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let mut seeded = Seeded::new(43);
    let mut all = topical(&mut seeded, 1_000, WIDTH);
    let allowance = Allowance { cell_rows: 200, run_rows: 150, ..Allowance::default() };
    for (name, blanks) in [("sound", 0), ("whole", 300)] {
        all.extend(vec![blank(WIDTH); blanks]);
        let codes: Vec<u8> = all.iter().flat_map(|vector| code(vector)).map(i8::cast_unsigned).collect();
        let span = Extent { first: 0, rows: thin(all.len()), width: thin(WIDTH) };
        laid(&rig, Path::new(name), &Laid { collection: &collection, span, codes: &codes, allowance })?;
    }
    for tag in ["centres", "members", "signs"] {
        let Halves { sound, whole } = halves(&rig, tag)?;
        assert!(!sound.is_empty() && whole.starts_with(&sound), "{tag} of the sound rows are as without the others");
    }
    let Halves { sound, whole } = halves(&rig, "centres")?;
    let own = whole.get(sound.len()..).ok_or("centres of their own")?;
    assert_eq!(own, vec![0_u8; 2 * 150_usize.div_ceil(64) * WIDTH], "two runs of 150 rows, 64 to a cluster");
    let opened = Vectors::open(rig.io(), Path::new("whole"), 1)?;
    let clusters = usize::try_from(opened.clustering().clusters)?;
    let ranking = ranked(rig.io(), &opened, &unit(&mut seeded, WIDTH), &(0..clusters), EVERY)?;
    let mut named: Vec<u32> = ranking.iter().map(|near| near.cluster).collect();
    named.sort_unstable();
    assert_eq!(named, (0..thin(sound.len() / WIDTH)).collect::<Vec<u32>>());
    Ok(())
}

#[test]
fn vectors_that_cancel_each_other_out_make_a_cluster_that_is_still_read() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(44);
    let one = unit(&mut seeded, WIDTH);
    let all = vec![one.iter().map(|value| -value).collect(), one.clone()];
    let opened = clustered(&rig, "opposed", &all)?;
    assert_eq!(found(&rig, &opened, &one, 2)?, best_of(&scored(&all, &one), 2));
    Ok(())
}

#[test]
fn files_of_nothing_but_rows_of_zeros_yield_nothing_and_count_as_covered() -> Tested {
    let rig = Rig::new();
    let query = unit(&mut Seeded::new(45), WIDTH);
    let all = vec![blank(WIDTH); 500];
    for opened in [open(&rig, "plain", &vectored(0, thin(WIDTH), &all))?, clustered(&rig, "clustered", &all)?] {
        assert_eq!(found(&rig, &opened, &query, 10)?, []);
        assert_eq!(covered(&[opened.into()]), 500);
    }
    Ok(())
}

#[test]
fn rows_asked_for_by_their_number_are_scored_but_for_rows_of_zeros() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(46);
    let query = unit(&mut seeded, WIDTH);
    let mut all = topical(&mut seeded, 100, WIDTH);
    for row in [10, 11, 99] {
        *all.get_mut(row).ok_or("a row")? = blank(WIDTH);
    }
    let asked = [99, 12, 10, 40, 11];
    let sound: Vec<Near> = scored(&all, &query).into_iter().filter(|near| [12, 40].contains(&near.row)).collect();
    for opened in [open(&rig, "plain", &vectored(0, thin(WIDTH), &all))?, clustered(&rig, "clustered", &all)?] {
        assert_eq!(rescored(rig.io(), &opened, &query, &asked)?, best_of(&sound, 2));
    }
    Ok(())
}

fn by_signs(all: &[Vec<f32>], query: &[f32], keep: usize) -> Vec<Near> {
    let apart = |row: &[f32]| -> u32 {
        signs(row).iter().zip(bits(query)).map(|(own, asked)| (own ^ asked).count_ones()).sum()
    };
    let mut nearest = scored(all, query);
    nearest.sort_by_key(|near| (all.get(at(near.row)).map(|row| apart(row)), near.row));
    nearest.truncate(probes(keep));
    best_of(&nearest, keep)
}

#[test]
fn rows_without_a_positive_value_are_ranked_by_their_signs_like_any_other() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(49);
    let mut all: Vec<Vec<f32>> = (0..3_000).map(|_| unit(&mut seeded, 8)).collect();
    for value in all.iter_mut().step_by(100).flatten() {
        *value = -value.abs();
    }
    for value in all.iter_mut().skip(1).step_by(3).filter_map(|row| row.first_mut()) {
        *value = FAINT;
    }
    let opened = open(&rig, "plain", &vectored(0, 8, &all))?;
    for positives in 0..=8 {
        let mut query: Vec<f32> = unit(&mut seeded, 8).into_iter().map(|value| -value.abs()).collect();
        for value in query.iter_mut().take(positives) {
            *value = value.abs();
        }
        assert_eq!(found(&rig, &opened, &query, 100)?, by_signs(&all, &query, 100), "{positives} positive values");
    }
    Ok(())
}
