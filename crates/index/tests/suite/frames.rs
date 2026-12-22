use sift_core::num::wide;
use sift_core::wire::Damaged;
use sift_index::frames::{MOST_FRAME, restored, squeezed, squeezing};
use sift_store::failure::Failure;

use crate::rig::Tested;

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
fn a_whole_frame_without_a_checksum_or_without_its_content_size_is_damaged() -> Tested {
    let raw = b"a frame that another writer made".repeat(8);
    let plain = mzstd::EncoderConfig::new().with_content_size(true).with_checksum(true);
    assert_eq!(restored(&squeezing(plain, &raw)?, wide(raw.len()))?, raw);
    let unsummed = mzstd::EncoderConfig::new().with_content_size(true).with_checksum(false);
    assert_eq!(restored(&squeezing(unsummed, &raw)?, wide(raw.len())), Err(Damaged));
    let unsized_frame = mzstd::EncoderConfig::new().with_content_size(false).with_checksum(true);
    assert_eq!(restored(&squeezing(unsized_frame, &raw)?, wide(raw.len())), Err(Damaged));
    Ok(())
}

#[test]
fn an_impossible_compressor_configuration_is_refused() {
    let config = mzstd::EncoderConfig::new().with_block_splitter_level(255);
    let expected =
        Failure::Refused { path: std::path::PathBuf::new(), reason: "a text frame could not be compressed".to_owned() };
    assert_eq!(squeezing(config, b"text"), Err(expected));
}
