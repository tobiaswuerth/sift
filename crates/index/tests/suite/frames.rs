use sift_core::num::{far, wide};
use sift_core::wire::Damaged;
use sift_index::frames::{MOST_FRAME, legacy_restored, restored, squeezed, squeezing};
use sift_store::failure::Failure;

use crate::rig::Tested;

pub(crate) fn legacy_squeezed(bytes: &[u8]) -> Vec<u8> {
    let length = bytes.len();
    let mut out = Vec::new();
    out.push(u8::try_from(length.min(15)).unwrap_or(15) << 4);
    if length >= 15 {
        let mut rest = length.saturating_sub(15);
        while rest >= 255 {
            out.push(255);
            rest = rest.saturating_sub(255);
        }
        out.push(u8::try_from(rest).unwrap_or(0));
    }
    out.extend_from_slice(bytes);
    out
}

#[test]
fn a_frame_survives_squeezing_and_a_wrong_one_is_damaged() -> Tested {
    let raw = b"abcabcabcabc the same again abcabcabcabc".repeat(20);
    let packed = squeezed(&raw)?;
    assert!(packed.len() < raw.len());
    assert_eq!(restored(&packed, wide(raw.len()))?, raw);
    assert_eq!(restored(&squeezed(b"")?, 0)?, b"");
    assert_eq!(restored(&packed, wide(raw.len()) - 1), Err(Damaged));
    assert_eq!(restored(&packed, wide(raw.len()) + 1), Err(Damaged));
    assert_eq!(restored(&packed, MOST_FRAME + 1), Err(Damaged));
    assert_eq!(restored(&[0xff, 0xff, 0xff], 50), Err(Damaged));
    Ok(())
}

#[test]
fn damage_at_any_byte_of_a_frame_is_refused() -> Tested {
    let raw = b"the quick brown fox jumps over the lazy dog\n".repeat(200);
    let packed = squeezed(&raw)?;
    for place in 0..packed.len() {
        for mask in [0x01_u8, 0x80] {
            let mut damaged = packed.clone();
            if let Some(byte) = damaged.get_mut(place) {
                *byte ^= mask;
            }
            assert_eq!(restored(&damaged, wide(raw.len())), Err(Damaged), "byte {place}");
        }
    }
    Ok(())
}

#[test]
fn a_frame_must_record_its_content_size_and_stay_within_the_bounds() -> Tested {
    let raw = b"content size is recorded in the header";
    let packed = squeezed(raw)?;
    assert_eq!(restored(&packed, wide(raw.len()).saturating_add(1)), Err(Damaged));
    assert_eq!(restored(&packed, MOST_FRAME + 1), Err(Damaged));
    let mut no_checksum = packed;
    if let Some(descriptor) = no_checksum.get_mut(4) {
        *descriptor &= !0x04;
    }
    assert_eq!(restored(&no_checksum, wide(raw.len())), Err(Damaged));
    Ok(())
}

#[test]
fn an_impossible_compressor_configuration_is_refused() {
    let config = mzstd::EncoderConfig::new().with_block_splitter_level(255);
    let expected =
        Failure::Refused { path: std::path::PathBuf::new(), reason: "a text frame could not be compressed".to_owned() };
    assert_eq!(squeezing(config, b"text"), Err(expected));
}

#[test]
fn a_legacy_frame_survives_squeezing_and_a_wrong_one_is_damaged() -> Tested {
    let raw = b"abcabcabcabc the same again abcabcabcabc".repeat(20);
    let packed = legacy_squeezed(&raw);
    assert_eq!(legacy_restored(&packed, wide(raw.len()))?, raw);
    assert_eq!(legacy_restored(&legacy_squeezed(b""), 0)?, b"");
    assert_eq!(legacy_restored(&packed, wide(raw.len()) - 1), Err(Damaged));
    assert_eq!(legacy_restored(&packed, MOST_FRAME + 1), Err(Damaged));
    assert_eq!(legacy_restored(&[0xff, 0xff, 0xff], 50), Err(Damaged));
    Ok(())
}

fn zeros_of(length: usize) -> Vec<u8> {
    let mut bytes = vec![0x1f, 0, 1, 0];
    let mut rest = length.saturating_sub(25);
    while rest >= 255 {
        bytes.push(255);
        rest = rest.saturating_sub(255);
    }
    bytes.push(u8::try_from(rest).unwrap_or(0));
    bytes.extend([0x50, 0, 0, 0, 0, 0]);
    bytes
}

#[test]
fn a_legacy_frame_of_the_most_bytes_is_restored_and_one_byte_more_is_damaged() {
    let most = far(MOST_FRAME);
    assert_eq!(legacy_restored(&zeros_of(most), MOST_FRAME).map(|bytes| bytes.len()), Ok(most));
    assert_eq!(legacy_restored(&zeros_of(most.saturating_add(1)), MOST_FRAME + 1), Err(Damaged));
}
