use sift_core::num::{far, wide};
use sift_core::wire::Damaged;
use sift_index::frames::{MOST_FRAME, restored, squeezed};

use crate::rig::Tested;

#[test]
fn a_frame_survives_squeezing_and_a_wrong_one_is_damaged() -> Tested {
    let raw = b"abcabcabcabc the same again abcabcabcabc".repeat(20);
    let packed = squeezed(&raw);
    assert!(packed.len() < raw.len());
    assert_eq!(restored(&packed, wide(raw.len()))?, raw);
    assert_eq!(restored(&squeezed(b""), 0)?, b"");
    assert_eq!(restored(&packed, wide(raw.len()) - 1), Err(Damaged));
    assert_eq!(restored(&packed, wide(raw.len()) + 1), Err(Damaged));
    assert_eq!(restored(&packed, MOST_FRAME + 1), Err(Damaged));
    assert_eq!(restored(&[0xff, 0xff, 0xff], 50), Err(Damaged));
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
fn a_frame_of_the_most_bytes_is_restored_and_one_byte_more_is_damaged() {
    let most = far(MOST_FRAME);
    assert_eq!(restored(&zeros_of(most), MOST_FRAME).map(|bytes| bytes.len()), Ok(most));
    assert_eq!(restored(&zeros_of(most.saturating_add(1)), MOST_FRAME + 1), Err(Damaged));
}
