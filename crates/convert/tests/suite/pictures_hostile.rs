use sift_core::num::{far, wide};
use sift_proto::converting::Message;
use sift_proto::readout::{MOST_READ_NAME, sound};
use sift_testkit::seeded::Seeded;

use crate::office::Tested;
use crate::picture_kit::{answers, seen, unhexed};
use crate::picture_samples::{
    FAX_TIFF, GIF, GRAY_JPEG, JPEG, JPEG_TIFF, LOSSLESS_WEBP, PNG, PRINT_JPEG, PROGRESSIVE_JPEG, TIFF, TURNED_JPEG,
    WEBP,
};
use crate::pictures::four_corners;

const ROUNDS: usize = 200;
const LONGEST: u16 = 20;
const POLYNOMIAL: u32 = 0xedb8_8320;
const PORTABLE: &[u8] = b"\x89PNG";
const GRAFTS: [&[u8]; 6] = [&[0xff; 4], &[0; 4], &[0xff, 0xda], &[0x7f, 0xff], &[1], b"IDAT"];

fn harmed(whole: &[u8], drawn: &mut Seeded) -> Tested<Vec<u8>> {
    let mut bytes = whole.to_vec();
    for _ in 0..=drawn.below(3) {
        let place = usize::try_from(drawn.below(wide(bytes.len()).saturating_add(1)))?;
        let end = place.saturating_add(usize::try_from(drawn.below(5))?).min(bytes.len());
        let graft = GRAFTS.get(usize::try_from(drawn.below(8))?).map_or_else(|| drawn.bytes(2), |graft| graft.to_vec());
        bytes.splice(place..end, graft);
    }
    if drawn.below(5) == 0 {
        bytes.truncate(usize::try_from(drawn.below(wide(bytes.len()).saturating_add(1)))?);
    }
    Ok(bytes)
}

fn remainder(bytes: &[u8]) -> u32 {
    let step = |left: u32, _: u32| if left & 1 == 1 { left >> 1 ^ POLYNOMIAL } else { left >> 1 };
    !bytes.iter().fold(u32::MAX, |left, byte| (0..8).fold(left ^ u32::from(*byte), step))
}

fn resealed(mut bytes: Vec<u8>) -> Vec<u8> {
    let mut start = 8_usize;
    while let Some(length) = bytes.get(start..).and_then(|rest| rest.first_chunk::<4>()).copied() {
        let end = start.saturating_add(8).saturating_add(far(u64::from(u32::from_be_bytes(length))));
        let Some(sum) = bytes.get(start.saturating_add(4)..end).map(remainder) else { break };
        let Some(kept) = bytes.get_mut(end..end.saturating_add(4)) else { break };
        kept.copy_from_slice(&sum.to_be_bytes());
        start = end.saturating_add(4);
    }
    bytes
}

fn fits(told: &Message) -> bool {
    if let Message::Drawn { page, .. } = told {
        let size = u64::from(page.width).saturating_mul(u64::from(page.height)).saturating_mul(3);
        return page.width.max(page.height) <= u32::from(LONGEST) && size > 0 && wide(page.pixels.len()) == size;
    }
    if let Message::Undrawn { reason, .. } | Message::Refused { reason, .. } = told {
        return !reason.is_empty() && wide(reason.len()) <= MOST_READ_NAME;
    }
    false
}

#[test]
fn hostile_pictures_are_read_or_refused() -> Tested<()> {
    let mut drawn = Seeded::new(4390);
    let mut samples = vec![four_corners().bytes()?];
    for sample in [PNG, JPEG, TURNED_JPEG, PROGRESSIVE_JPEG, GRAY_JPEG, PRINT_JPEG, GIF, WEBP, LOSSLESS_WEBP] {
        samples.push(unhexed(sample)?);
    }
    for sample in [TIFF, JPEG_TIFF, FAX_TIFF] {
        samples.push(unhexed(sample)?);
    }
    let mut faults = Vec::new();
    for (place, whole) in samples.iter().enumerate() {
        for round in 0..ROUNDS {
            let bytes = harmed(whole, &mut drawn)?;
            let bytes = if bytes.starts_with(PORTABLE) { resealed(bytes) } else { bytes };
            let read = seen("a.png", bytes.clone());
            let told = answers("a.png", bytes, &[1, 2], LONGEST)?;
            let refused = told.iter().any(|told| matches!(told, Message::Refused { .. }));
            if read.is_ok_and(|read| !sound(&read)) || !told.iter().all(fits) || !(refused || told.len() == 2) {
                faults.push((place, round, told));
            }
        }
    }
    assert_eq!(faults, Vec::new());
    Ok(())
}
