use std::iter::from_fn;

use sift_core::num::at;

use crate::fault::ConvertFault;
use crate::picture::refusal::undecoded;
use crate::picture::size::PictureSize;

const WEBP_HEAD: usize = 12;
const MOVING_HEAD: usize = 16;
const MOVING: &[u8; 4] = b"ANMF";
const SIDE_BITS: u32 = 14;
const SIDE: u32 = 0x3fff;
const LARGER: &str = "its frame is larger than the picture";

struct WebpChunk<'a> {
    name: &'a [u8; 4],
    held: &'a [u8],
}

struct Sides {
    width: u32,
    height: u32,
}

impl WebpChunk<'_> {
    fn sides(&self) -> Option<Sides> {
        match self.name {
            b"VP8 " => {
                let sides = u32::from_le_bytes(*self.held.get(6..)?.first_chunk()?);
                Some(Sides { width: sides & SIDE, height: sides.unbounded_shr(u16::BITS) & SIDE })
            }
            b"VP8L" => {
                let sides = u32::from_le_bytes(*self.held.get(1..)?.first_chunk()?);
                let [width, height] =
                    [sides, sides.unbounded_shr(SIDE_BITS)].map(|side| (side & SIDE).saturating_add(1));
                Some(Sides { width, height })
            }
            _ => None,
        }
    }
}

fn chunks(bytes: &[u8]) -> impl Iterator<Item = WebpChunk<'_>> {
    let mut rest = bytes;
    from_fn(move || {
        let (name, after) = rest.split_first_chunk()?;
        let (length, after) = after.split_first_chunk()?;
        let length = at(u32::from_le_bytes(*length));
        rest = after.get(length.next_multiple_of(2)..).unwrap_or_default();
        Some(WebpChunk { name, held: after.get(..length).unwrap_or(after) })
    })
}

pub(crate) fn check_frames(bytes: &[u8], size: PictureSize) -> Result<(), ConvertFault> {
    let whole = || chunks(bytes.get(WEBP_HEAD..).unwrap_or_default());
    let moving = whole().filter(|chunk| chunk.name == MOVING);
    let inner = moving.flat_map(|chunk| chunks(chunk.held.get(MOVING_HEAD..).unwrap_or_default()));
    let mut sides = whole().chain(inner).filter_map(|chunk| chunk.sides());
    if sides.any(|sides| sides.width > size.width || sides.height > size.height) {
        return Err(undecoded(LARGER));
    }
    Ok(())
}
