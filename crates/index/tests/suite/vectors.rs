use std::path::{Path, PathBuf};

use sift_core::num::thin;
use sift_core::wire::Writer;
use sift_index::vectors::{Extent, Vectors, alike, bits, code, coded, stride};
use sift_store::container::{Packed, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::seeded::Seeded;

use crate::rig::{Rig, Tested};

pub(crate) fn vectored(first: u32, width: u32, rows: &[Vec<f32>]) -> Packed {
    let codes: Vec<u8> = rows.iter().flat_map(|row| code(row)).map(i8::cast_unsigned).collect();
    coded(Extent { first, rows: thin(rows.len()), width }, &codes)
}

pub(crate) fn signs(vector: &[f32]) -> Vec<u8> {
    bits(&code(vector).into_iter().map(f32::from).collect::<Vec<f32>>())
}

pub(crate) fn open(rig: &Rig, name: &str, packed: &Packed) -> Result<Vectors, Failure> {
    rig.files.write(Path::new(name), &packed.bytes)?;
    Vectors::open(rig.io(), Path::new(name), 1)
}

pub(crate) fn unit(seeded: &mut Seeded, width: usize) -> Vec<f32> {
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
    for number in numbers.into_iter().chain([0, 0]) {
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
    let rig = Rig::new();
    let io = rig.io();
    let mut seeded = Seeded::new(2);
    let rows: Vec<Vec<f32>> = (0..5).map(|_| unit(&mut seeded, 20)).collect();
    let opened = open(&rig, "held", &vectored(7, 20, &rows))?;
    assert_eq!((opened.first(), opened.rows(), opened.width(), opened.id(), stride(opened.width())), (7, 5, 20, 1, 3));
    let own: Vec<u8> = rows.iter().flat_map(|row| signs(row)).collect();
    assert_eq!(opened.bits(io, 0..5)?, own);
    assert_eq!(opened.bits(io, 1..3)?, own.get(3..9).unwrap_or_default());
    let codes: Vec<u8> = rows.iter().flat_map(|row| code(row)).map(i8::cast_unsigned).collect();
    assert_eq!(opened.codes(io, 2..4)?, codes.get(40..80).unwrap_or_default());
    let of = |row: usize| codes.get(row * 20..(row + 1) * 20).unwrap_or_default();
    assert_eq!(opened.codes_of(io, &[3, 0, 3, 4])?, [of(3), of(0), of(3), of(4)].concat());
    assert_eq!(opened.codes_of(io, &[])?, b"");
    for outside in [5, u32::MAX] {
        assert_eq!(opened.codes_of(io, &[0, outside]), Err(Failure::Damaged(PathBuf::from("held"))), "{outside}");
    }
    Ok(())
}

#[test]
fn a_dimension_too_small_for_a_code_has_no_sign_bit_in_the_file() -> Tested {
    let rig = Rig::new();
    let faint = vec![0.9, 0.001, -0.9, -0.001, 0.0, 0.5, 0.004, 0.3, 0.2];
    let steps = [61_i8, 0, -61, 0, 0, 34, 0, 20, 13];
    assert_eq!((code(&faint), bits(&faint)), (steps.to_vec(), vec![0b1110_0011, 0b1]));
    let opened = open(&rig, "faint", &vectored(0, 9, &[faint.clone(), faint]))?;
    assert_eq!(opened.bits(rig.io(), 0..2)?, [0b1010_0001, 0b1, 0b1010_0001, 0b1]);
    Ok(())
}

#[test]
fn an_extent_whose_rows_run_past_the_last_row_is_refused() {
    let rig = Rig::new();
    let head = headed([u64::from(u32::MAX), 1, 8]);
    let payload = packed(&[
        Tagged { tag: "head", bytes: &head },
        Tagged { tag: "bits", bytes: &[0] },
        Tagged { tag: "codes", bytes: &[0; 8] },
    ]);
    let opened = open(&rig, "over", &payload);
    assert_eq!(opened.err(), Some(Failure::Damaged(PathBuf::from("over"))));
}

#[test]
fn a_damaged_head_a_zero_width_or_lengths_that_do_not_fit_are_refused() {
    let rig = Rig::new();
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
        ("few_codes", sound, two_rows.to_vec(), vec![0; 31], false),
        ("more_rows", headed([0, 3, 16]), two_rows.to_vec(), two_codes.to_vec(), false),
    ];
    for (name, head, bits, codes, whole) in cases {
        let opened = open(
            &rig,
            name,
            &packed(&[
                Tagged { tag: "head", bytes: &head },
                Tagged { tag: "bits", bytes: &bits },
                Tagged { tag: "codes", bytes: &codes },
            ]),
        );
        let expected = (!whole).then(|| Failure::Damaged(PathBuf::from(name)));
        assert_eq!(opened.err(), expected, "{name}");
    }
}

#[test]
fn a_vector_is_coded_by_its_direction_and_one_too_small_to_measure_is_coded_to_zero() {
    assert_eq!(code(&[3.0; 16]), [32_i8; 16]);
    assert_eq!(code(&[1.0; 16]), [32_i8; 16]);
    assert_eq!(code(&[1.0e-30; 16]), [0_i8; 16]);
}

#[test]
fn a_vector_of_length_one_never_gets_a_code_of_zeros_however_even_or_steep_it_is() {
    for width in [1_u16, 2, 16, 1_024, 4_096] {
        let even = vec![1.0 / f32::from(width).sqrt(); usize::from(width)];
        let steep = (0..width).map(|place| if place + 1 == width { -1.0 } else { 0.0 }).collect::<Vec<f32>>();
        assert!(code(&even).iter().all(|step| *step >= 31), "{width}");
        assert_eq!(code(&steep).iter().filter(|step| **step <= -31).count(), 1, "{width}");
    }
}
