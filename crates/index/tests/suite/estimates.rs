use sift_core::num::{at, thin};
use sift_core::rows::RowSet;
use sift_index::cluster::nearest;
use sift_index::probe::{guessed, ranked};
use sift_index::residue::{Aim, residue};
use sift_index::scan::Sought;
use sift_index::vectors::{Vectors, code, shortened};
use sift_testkit::seeded::Seeded;

use crate::clustered::{clustered, topical};
use crate::rig::{Rig, Tested};
use crate::vectors::unit;

const FILE: &str = "estimated";
const MEMBER: usize = 12;
const CLOSE: f64 = 1e-4;

struct Shown {
    rig: Rig,
    opened: Vectors,
    codes: Vec<Vec<f64>>,
    centres: Vec<Vec<f64>>,
    homes: Vec<usize>,
}

fn numbers(bytes: &[u8]) -> Vec<f64> {
    bytes.iter().map(|byte| f64::from(byte.cast_signed())).collect()
}

fn shown(rows: usize, width: usize) -> Result<Shown, Box<dyn std::error::Error>> {
    let (rig, mut seeded) = (Rig::new(), Seeded::new(83));
    let opened = clustered(&rig, FILE, &topical(&mut seeded, rows, width))?;
    let codes = opened.codes(rig.io(), 0..thin(rows))?.chunks(width).map(numbers).collect();
    let sections = rig.sections(FILE, &["starts", "members", "centres"])?;
    let [(_, starts), (_, members), (_, centres)] = sections.as_slice() else { return Err("three sections".into()) };
    let starts: Vec<usize> = starts.as_chunks::<4>().0.iter().map(|four| at(u32::from_le_bytes(*four))).collect();
    let mut homes = vec![0; rows];
    for (place, member) in members.as_chunks::<MEMBER>().0.iter().enumerate() {
        let row = at(u32::from_le_bytes(*member.first_chunk::<4>().ok_or("a row")?));
        *homes.get_mut(row).ok_or("a row of the file")? =
            starts.partition_point(|start| *start <= place).saturating_sub(1);
    }
    let centres = centres.chunks(width).map(numbers).collect();
    Ok(Shown { rig, opened, codes, centres, homes })
}

fn dot(one: &[f64], other: &[f64]) -> f64 {
    one.iter().zip(other).map(|(left, right)| left * right).sum()
}

fn whole(vector: &[f64]) -> f64 {
    dot(vector, vector).sqrt()
}

impl Shown {
    fn estimate(&self, row: usize, query: &[f64]) -> Option<f64> {
        let (own, centre) = (self.codes.get(row)?, self.centres.get(*self.homes.get(row)?)?);
        let (size, middle) = (whole(own), whole(centre));
        let apart: Vec<f64> =
            own.iter().zip(centre).take(query.len()).map(|(one, mid)| one / size - mid / middle).collect();
        let scale = dot(&apart, &apart) / apart.iter().map(|rest| rest.abs()).sum::<f64>();
        let along: f64 = apart.iter().zip(query).map(|(rest, asked)| if *rest > 0.0 { *asked } else { -asked }).sum();
        let kept = whole(own.get(..query.len())?) / size;
        Some(scale.mul_add(along, dot(query, centre) / middle) / kept)
    }
}

fn scored(nearness: u32) -> f64 {
    let positive = nearness >> 31 == 1;
    f64::from(f32::from_bits(if positive { nearness ^ (1 << 31) } else { !nearness }))
}

#[test]
fn every_row_of_the_clusters_read_is_estimated_by_the_formula_whatever_is_barred_beside_it() -> Tested {
    for (rows, width, short) in [(500, 32, 32), (300, 520, 512)] {
        let shown = shown(rows, width)?;
        let clusters: Vec<u32> = (0..shown.opened.clustering().clusters).collect();
        assert!(clusters.len() > 3, "{} clusters", clusters.len());
        let query = shortened(&unit(&mut Seeded::new(89), width), thin(short));
        let asked: Vec<f64> = query.iter().map(|value| f64::from(*value)).collect();
        for every in [rows, 3] {
            let mut barred = RowSet::empty(thin(rows));
            (0..thin(rows)).step_by(every).for_each(|row| barred.insert(row));
            let sought = Sought { query: &query, keep: rows, barred: &barred };
            let guesses = guessed(shown.rig.io(), &shown.opened, &sought, &clusters, &mut || false)?.found;
            assert_eq!(guesses.len(), rows - at(barred.count()));
            for guess in guesses {
                let expected = shown.estimate(at(guess.row), &asked).ok_or("a row")?;
                let near = (scored(guess.nearness) - expected).abs() < CLOSE;
                assert!(near, "width {width}, row {}: {} for {expected}", guess.row, scored(guess.nearness));
            }
        }
    }
    Ok(())
}

#[test]
fn clusters_are_ranked_by_the_products_of_their_centres_and_the_question_and_the_best_is_read_first() -> Tested {
    let shown = shown(600, 32)?;
    let (io, every) = (shown.rig.io(), 0..at(shown.opened.clustering().clusters));
    for seed in 0..5 {
        let query = unit(&mut Seeded::new(seed), 32);
        let asked: Vec<f64> = code(&query).into_iter().map(f64::from).collect();
        let products: Vec<f64> = shown.centres.iter().map(|centre| dot(&asked, centre)).collect();
        let all = ranked(io, &shown.opened, &query, &every, u64::MAX)?;
        assert_eq!(all.len(), products.len());
        for near in &all {
            assert_eq!(Some(&f64::from(near.score)), products.get(at(near.cluster)), "seed {seed}");
        }
        let best = products.iter().copied().fold(f64::MIN, f64::max);
        let first = ranked(io, &shown.opened, &query, &every, 1)?;
        assert_eq!(first.iter().map(|near| f64::from(near.score)).collect::<Vec<_>>(), [best], "seed {seed}");
    }
    Ok(())
}

#[test]
fn a_centre_is_the_code_of_the_sum_of_its_rows() -> Tested {
    let shown = shown(400, 32)?;
    for (cluster, centre) in shown.centres.iter().enumerate() {
        let rows = shown.homes.iter().enumerate().filter(|(_, home)| **home == cluster).map(|(row, _)| thin(row));
        let mut sums = vec![0.0_f32; 32];
        for row in rows {
            let own = shown.opened.codes(shown.rig.io(), row..row.saturating_add(1))?;
            sums.iter_mut().zip(own).for_each(|(sum, value)| *sum += f32::from(value.cast_signed()));
        }
        assert_eq!(code(&sums).into_iter().map(f64::from).collect::<Vec<_>>(), *centre, "cluster {cluster}");
    }
    Ok(())
}

#[test]
fn what_is_kept_of_a_row_and_what_a_question_makes_of_it_are_the_sums_made_by_hand() {
    let (own, centre) = ([3, 4, 0].map(i8::cast_unsigned), [0, 0, 5].map(i8::cast_unsigned));
    let kept = residue(&own, &centre, 3);
    assert_eq!((kept.signs, kept.own), (vec![0b011], 1.0));
    assert!((kept.scale - 2.0 / 2.4).abs() < 1e-6, "{}", kept.scale);
    let shorter = residue(&own, &centre, 1);
    assert_eq!((shorter.signs, shorter.own, shorter.scale), (vec![0b1], 0.6, 0.6));
    let same = residue(&own, &own, 3);
    assert_eq!((same.scale, same.own), (0.0, 1.0));
    let aim = Aim::new(&[1.0, 2.0, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 8.0, 16.0, 32.0], 10);
    assert_eq!((aim.along(&[0b011, 0b10]), aim.along(&[0, 0]), aim.along(&[0xff, 0xff])), (7.0, -31.0, 31.0));
    let wide = [0, 0, 3, 0, 0, 0, 0, 0, 0, 4, 0].map(i8::cast_unsigned);
    assert_eq!(aim.centre(&wide), 76.0 / 5.0);
}

#[test]
fn the_nearest_centre_is_the_one_of_the_largest_product() {
    let centres = [10, 0, 0, 10, 7, 7].map(i8::cast_unsigned);
    let asked = [[9, 1], [1, 9], [5, 5], [-9, 1]].map(|code| nearest(&code.map(i8::cast_unsigned), &centres, 2));
    assert_eq!(asked, [0, 1, 2, 1]);
}
