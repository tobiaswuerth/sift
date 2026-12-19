use sift_model::reference::{Case, Reference};
use sift_model::unfit::Unfit;
use sift_testkit::seeded::Seeded;

use crate::parts::Tested;

const ROUNDS: u32 = 400;
const SEED: u64 = 0x4d04_0003;

fn sample() -> Result<Reference, Unfit> {
    Reference::new(
        2,
        vec![Case { ids: vec![1, 2, 3], output: vec![0.5, -1.0] }, Case { ids: vec![9], output: vec![0.0, 2.5] }],
    )
}

fn cut_off(because: &Unfit) -> bool {
    matches!(because, Unfit::Part { what: reason, .. } if reason.contains("cut off"))
}

fn assert_says(bytes: &[u8], word: &str) -> Tested {
    let reason = match Reference::read(bytes) {
        Err(Unfit::Part { what, .. }) => what,
        other => return Err(format!("{word}: {other:?}").into()),
    };
    assert!(reason.contains(word), "{word}: {reason}");
    Ok(())
}

#[test]
fn a_reference_is_its_magic_format_counts_then_ids_and_outputs_little_endian() -> Tested {
    let expected: Vec<u8> = [
        b"SREF".as_slice(),
        &1_u32.to_le_bytes(),
        &2_u32.to_le_bytes(),
        &2_u32.to_le_bytes(),
        &3_u32.to_le_bytes(),
        &[1_u32, 2, 3].iter().flat_map(|id| id.to_le_bytes()).collect::<Vec<u8>>(),
        &[0.5_f32, -1.0].iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>(),
        &1_u32.to_le_bytes(),
        &9_u32.to_le_bytes(),
        &[0.0_f32, 2.5].iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>(),
    ]
    .concat();
    assert_eq!(sample()?.bytes(), expected);
    Ok(())
}

#[test]
fn what_is_written_is_read_back() -> Tested {
    let written = sample()?;
    let read = Reference::read(&written.bytes())?;
    assert_eq!(read, written);
    assert_eq!(read.width(), 2);
    assert_eq!(read.cases().len(), 2);
    assert_eq!(read.cases().first().map(|case| case.ids.clone()), Some(vec![1, 2, 3]));
    Ok(())
}

#[test]
fn bytes_that_are_not_a_reference_are_refused_with_their_reason() -> Tested {
    let good = sample()?.bytes();
    let mut magic = good.clone();
    magic.splice(0..1, *b"X");
    assert_says(&magic, "magic word")?;
    let mut format = good.clone();
    format.splice(4..8, 2_u32.to_le_bytes());
    assert_says(&format, "format 2")?;
    let mut cases = good.clone();
    cases.splice(8..12, 257_u32.to_le_bytes());
    assert_says(&cases, "256")?;
    let mut width = good.clone();
    width.splice(12..16, 1025_u32.to_le_bytes());
    assert_says(&width, "1 and 1024")?;
    let mut long = good.clone();
    long.splice(16..20, 8193_u32.to_le_bytes());
    assert_says(&long, "1 and 8192")?;
    let mut huge = good.clone();
    huge.splice(8..12, u32::MAX.to_le_bytes());
    assert_says(&huge, "256")?;
    let mut nan = good.clone();
    let place = good.len() - 4;
    nan.splice(place.., f32::NAN.to_le_bytes());
    assert_says(&nan, "finite")?;
    Ok(())
}

#[test]
fn every_truncation_and_any_trailing_byte_is_refused() -> Tested {
    let good = sample()?.bytes();
    for end in 0..good.len() {
        let cut = good.get(..end).ok_or("range")?;
        assert!(Reference::read(cut).err().is_some_and(|because| cut_off(&because)), "{end}");
    }
    let mut more = good;
    more.push(0);
    assert_says(&more, "1 bytes after")?;
    Ok(())
}

fn hostile(seeded: &mut Seeded) -> Vec<u8> {
    let mut bytes = sample().map_or_default(|reference| reference.bytes());
    for _ in 0..=seeded.below(3) {
        let at = usize::try_from(seeded.below(u64::try_from(bytes.len()).unwrap_or(1).max(1))).unwrap_or(0);
        match seeded.below(4) {
            0 => bytes.truncate(at),
            1 => bytes.splice(at..at, seeded.bytes(2)).for_each(drop),
            2 => bytes.splice(at..at.saturating_add(4).min(bytes.len()), u32::MAX.to_le_bytes()).for_each(drop),
            _ => bytes = seeded.bytes(at),
        }
    }
    bytes
}

#[test]
fn hostile_references_are_refused() {
    let mut seeded = Seeded::new(SEED);
    let (mut read, mut refused) = (0_u32, 0_u32);
    for _ in 0..ROUNDS {
        match Reference::read(&hostile(&mut seeded)) {
            Ok(reference) => {
                assert_eq!(Reference::read(&reference.bytes()), Ok(reference));
                read += 1;
            }
            Err(unfit) => {
                assert!(unfit.to_string().contains("reference.bin"), "{unfit}");
                refused += 1;
            }
        }
    }
    assert!(read > 0 && refused > 0, "{read} read, {refused} refused");
}

fn built(width: u32, ids: Vec<u32>, output: Vec<f32>) -> Result<Reference, Unfit> {
    Reference::new(width, vec![Case { ids, output }])
}

fn assert_refuses(built: Result<Reference, Unfit>, word: &str) -> Tested {
    match built {
        Err(Unfit::Part { what: reason, .. }) if reason.contains(word) => Ok(()),
        other => Err(format!("{word}: {other:?}").into()),
    }
}

#[test]
fn a_reference_holds_between_one_and_256_cases() -> Tested {
    let case = || Case { ids: vec![1], output: vec![0.5] };
    assert_refuses(Reference::new(1, vec![]), "no cases")?;
    assert_refuses(Reference::new(1, (0..257).map(|_| case()).collect()), "256")?;
    assert_eq!(Reference::new(1, (0..256).map(|_| case()).collect())?.cases().len(), 256);
    Ok(())
}

#[test]
fn a_reference_has_a_width_between_1_and_1024() -> Tested {
    for width in [0, 1025] {
        assert_refuses(built(width, vec![1], vec![0.5; sift_core::num::at(width)]), "1 and 1024")?;
    }
    assert_eq!(built(1024, vec![1], vec![0.5; 1024])?.width(), 1024);
    Ok(())
}

#[test]
fn a_case_holds_between_1_and_8192_ids_and_as_many_finite_values_as_the_width() -> Tested {
    assert_refuses(built(1, vec![], vec![0.5]), "1 and 8192")?;
    assert_refuses(built(1, vec![1; 8193], vec![0.5]), "1 and 8192")?;
    assert_eq!(built(1, vec![1; 8192], vec![0.5])?.cases().len(), 1);
    assert_refuses(built(2, vec![1], vec![0.5]), "2 values")?;
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_refuses(built(1, vec![1], vec![bad]), "finite")?;
    }
    Ok(())
}
