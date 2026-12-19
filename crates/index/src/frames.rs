use lz4_flex::block::DecompressError;
use sift_core::num::far;
use sift_core::wire::Damaged;

pub const MOST_FRAME: u64 = 1 << 27;

#[must_use]
pub fn squeezed(bytes: &[u8]) -> Vec<u8> {
    lz4_flex::block::compress(bytes)
}

pub fn restored(bytes: &[u8], raw: u64) -> Result<Vec<u8>, Damaged> {
    if raw > MOST_FRAME {
        return Err(Damaged);
    }
    let restored = lz4_flex::block::decompress(bytes, far(raw)).map_err(broken)?;
    if restored.len() == far(raw) { Ok(restored) } else { Err(Damaged) }
}

const fn broken(_fault: DecompressError) -> Damaged {
    Damaged
}
