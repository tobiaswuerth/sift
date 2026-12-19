use sift_core::num::wide;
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
