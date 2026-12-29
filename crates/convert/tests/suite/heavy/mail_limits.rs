use crate::office::Tested;
use crate::zipped::packed;
use crate::zipped::raw;
use crate::zipped::read;
use crate::zipped::refused;
use crate::zipped_hostile::first_at;
use crate::zipped_hostile::patched;

const MOST_INSIDE: usize = 64 << 20;

#[test]
fn an_inner_file_that_unpacks_to_more_than_its_header_declares_is_refused_alone() -> Tested<()> {
    let big = vec![b' '; MOST_INSIDE + 16];
    let stored = packed(zip::CompressionMethod::Stored, &[("big.txt", &big), ("kept.txt", b"Kept\n")])?;
    let local = first_at(&stored, &[0x50, 0x4b, 0x03, 0x04])?;
    let central = first_at(&stored, &[0x50, 0x4b, 0x01, 0x02])?;
    let size = 1000_u32.to_le_bytes();
    let lying = patched(patched(stored, local.saturating_add(22), &size)?, central.saturating_add(24), &size)?;
    let readouts = read(lying)?;
    let reason = "cannot be unpacked: File is larger than its declared uncompressed size";
    assert_eq!(readouts.get(1), Some(&refused("big.txt", reason)));
    assert_eq!(readouts.get(2), Some(&raw("kept.txt", b"Kept\n")));
    Ok(())
}
