use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::rows::RowSet;
use sift_core::time::Deadline;
use sift_core::wire::Writer;
use sift_index::scan::{covered, nearest};
use sift_index::vectors::{Vectors, alike, bits, code, vectored};
use sift_store::cache::Cache;
use sift_store::container::packed;
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Bench {
    files: Memory,
    cache: Cache,
    deadline: Deadline,
}

impl Bench {
    fn new() -> Self {
        let clock = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
        Self { files: Memory::new(clock), cache: Cache::new(0), deadline }
    }

    fn io(&self) -> Io<'_> {
        Io { files: &self.files, cache: &self.cache, deadline: self.deadline }
    }

    fn open(&self, name: &str, bytes: &[u8]) -> Result<Vectors, Failure> {
        self.files.write(Path::new(name), bytes)?;
        Vectors::open(self.io(), Path::new(name), 1)
    }
}

fn unit(seeded: &mut Seeded, width: usize) -> Vec<f32> {
    let mut vector: Vec<f32> =
        (0..width).map(|_| f32::from(u16::try_from(seeded.below(65536)).unwrap_or(0)) / 32768.0 - 1.0).collect();
    let size = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    for value in &mut vector {
        *value /= size;
    }
    vector
}

fn headed(numbers: [u64; 3]) -> Vec<u8> {
    let mut head = Writer::default();
    for number in numbers {
        head.number(number);
    }
    head.finish()
}

#[test]
fn a_vector_is_cut_to_its_sign_bits_and_its_codes() {
    assert_eq!(bits(&[1.0, -1.0, 0.5, 0.0, -0.0, 2.0, -3.0, 0.1, 4.0]), [0b1010_0101, 0b1]);
    assert_eq!(bits(&[]), Vec::<u8>::new());
    let mut seeded = Seeded::new(5);
    for _ in 0..20 {
        let vector = unit(&mut seeded, 64);
        let coded = code(&vector);
        assert_eq!(coded.len(), vector.len());
        for (value, step) in vector.iter().zip(&coded) {
            assert!(value * f32::from(*step) >= 0.0, "the code never flips the sign of {value}");
            assert!(value.abs() < 0.2 || *step != 0, "the code keeps {value}");
        }
    }
    let spike: Vec<f32> = (0..16).map(|place| if place == 1 { -1.0 } else { 0.0 }).collect();
    assert_eq!(code(&spike).iter().map(|step| i32::from(*step)).sum::<i32>(), -127);
}

#[test]
fn the_score_of_a_code_follows_the_cosine_and_a_zero_vector_scores_zero() {
    let mut seeded = Seeded::new(11);
    for noise in 0..30_u16 {
        let query = unit(&mut seeded, 256);
        let other = unit(&mut seeded, 256);
        let mixed: Vec<f32> = query.iter().zip(&other).map(|(one, two)| one + two * f32::from(noise) / 10.0).collect();
        let size = mixed.iter().map(|value| value * value).sum::<f32>().sqrt();
        let target: Vec<f32> = mixed.iter().map(|value| value / size).collect();
        let exact: f32 = query.iter().zip(&target).map(|(one, two)| one * two).sum();
        let estimate = alike(&query, &code(&target));
        assert!((exact - estimate).abs() < 0.05, "noise {noise}: exact {exact}, estimate {estimate}");
    }
    assert_eq!(alike(&[0.5; 8], &[0; 8]), 0.0);
    assert_eq!(alike(&[0.0; 8], &code(&[1.0; 8])), 0.0);
}

#[test]
fn written_vectors_open_with_their_place_and_return_what_was_written() -> Tested {
    let bench = Bench::new();
    let mut seeded = Seeded::new(2);
    let rows: Vec<Vec<f32>> = (0..5).map(|_| unit(&mut seeded, 20)).collect();
    let opened = bench.open("held", &vectored(7, 20, &rows))?;
    assert_eq!((opened.first, opened.rows, opened.width, opened.id, opened.stride()), (7, 5, 20, 1, 3));
    let signs: Vec<u8> = rows.iter().flat_map(|row| bits(row)).collect();
    assert_eq!(opened.bits(bench.io(), 0..5)?, signs);
    assert_eq!(opened.bits(bench.io(), 1..3)?, signs.get(3..9).unwrap_or_default());
    for (place, row) in (0..).zip(&rows) {
        assert_eq!(opened.code(bench.io(), place)?, code(row));
    }
    assert!(opened.code(bench.io(), 5).is_err());
    Ok(())
}

#[test]
fn a_damaged_head_a_zero_width_or_lengths_that_do_not_fit_are_refused() {
    let bench = Bench::new();
    let (two_rows, two_codes) = ([0_u8; 4], [0_u8; 32]);
    let sound = headed([0, 2, 16]);
    let mut padded = sound.clone();
    padded.push(0);
    let cases = [
        ("sound", sound.clone(), two_rows.to_vec(), two_codes.to_vec(), true),
        ("cut", vec![0x80], two_rows.to_vec(), two_codes.to_vec(), false),
        ("padded", padded, two_rows.to_vec(), two_codes.to_vec(), false),
        ("zero", headed([0, 2, 0]), Vec::new(), Vec::new(), false),
        ("few_bits", sound.clone(), vec![0; 3], two_codes.to_vec(), false),
        ("few_codes", sound.clone(), two_rows.to_vec(), vec![0; 31], false),
        ("more_rows", headed([0, 3, 16]), two_rows.to_vec(), two_codes.to_vec(), false),
    ];
    for (name, head, bits, codes, whole) in cases {
        let opened = bench.open(name, &packed(&[("head", &head), ("bits", &bits), ("codes", &codes)]));
        let expected = (!whole).then(|| Failure::Damaged(PathBuf::from(name)));
        assert_eq!(opened.err(), expected, "{name}");
    }
}

struct Scanned {
    all: Vec<Vec<f32>>,
    query: Vec<f32>,
    opened: Vectors,
    barred: RowSet,
}

const FIRST: u32 = 10;

fn scanned(bench: &Bench) -> Result<Scanned, Failure> {
    let mut seeded = Seeded::new(8);
    let all: Vec<Vec<f32>> = (0..240).map(|_| unit(&mut seeded, 64)).collect();
    let query = unit(&mut seeded, 64);
    let opened = bench.open("scan", &vectored(FIRST, 64, &all))?;
    let mut barred = RowSet::empty(FIRST + 240);
    for row in (FIRST..FIRST + 240).step_by(7) {
        barred.insert(row);
    }
    Ok(Scanned { all, query, opened, barred })
}

#[test]
fn the_nearest_rows_are_exactly_the_best_by_code_without_the_barred_ones() -> Tested {
    let bench = Bench::new();
    let held = scanned(&bench)?;
    let mut reference: Vec<(u32, f32)> = (FIRST..)
        .zip(&held.all)
        .filter(|(row, _)| !held.barred.contains(*row))
        .map(|(row, vector)| (row, alike(&held.query, &code(vector))))
        .collect();
    reference.sort_by(|one, other| other.1.total_cmp(&one.1).then(one.0.cmp(&other.0)));
    for keep in [1, 5, 40] {
        let found = nearest(bench.io(), &held.opened, &held.query, (keep, &held.barred), &mut || false)?;
        assert!(found.whole);
        let rows: Vec<(u32, f32)> = found.found.iter().map(|near| (near.row, near.score)).collect();
        assert_eq!(rows, reference.get(..keep).unwrap_or_default(), "keep {keep}");
    }
    let nothing = RowSet::empty(FIRST + 240);
    let all = nearest(bench.io(), &held.opened, &held.query, (1000, &nothing), &mut || false)?;
    assert_eq!(all.found.len(), 240);
    Ok(())
}

#[test]
fn a_scan_that_is_late_says_it_is_not_whole() -> Tested {
    let bench = Bench::new();
    let held = scanned(&bench)?;
    let none = nearest(bench.io(), &held.opened, &held.query, (5, &held.barred), &mut || true)?;
    assert!(!none.whole && none.found.is_empty());
    let wide: Vec<Vec<f32>> = vec![vec![1.0; 8]; 9000];
    let big = bench.open("big", &vectored(0, 8, &wide))?;
    let mut asked = 0;
    let mut late = || {
        asked += 1;
        asked > 1
    };
    let part = nearest(bench.io(), &big, &[1.0; 8], (5, &RowSet::empty(9000)), &mut late)?;
    assert!(!part.whole);
    assert_eq!(part.found.len(), 5);
    assert!(part.found.iter().all(|near| near.row < 8192));
    Ok(())
}

#[test]
fn what_the_parts_cover_runs_to_the_end_of_the_last_row() -> Tested {
    let bench = Bench::new();
    let rows = vec![vec![1.0_f32; 8]; 3];
    let low = Arc::new(bench.open("low", &vectored(0, 8, &rows))?);
    let high = Arc::new(bench.open("high", &vectored(3, 8, rows.get(..2).unwrap_or_default()))?);
    assert_eq!(covered(&[]), 0);
    assert_eq!(covered(std::slice::from_ref(&low)), 3);
    assert_eq!(covered(&[high.clone(), low.clone()]), 5);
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
