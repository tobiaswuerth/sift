use sift_core::num::at;

use crate::fault::ConvertFault;
use crate::picture::refusal::{cut_header, unsupported};
use crate::picture::size::PictureSize;
use crate::picture::turning::{FROM_BELOW, Reflection};

const FILE_HEAD: usize = 14;
const ROWS_PLACE: usize = 10;
const FIRST_HEAD: usize = 12;
const LEAST_HEAD: usize = 40;
const HEAD_WITH_MASKS: usize = 52;
const HEAD_WITH_ALPHA: usize = 56;
const MOST_COLOURS: usize = 256;
const UNCOMPRESSED: u32 = 0;
const RUNS_OF_EIGHT: u32 = 1;
const RUNS_OF_FOUR: u32 = 2;
const BY_MASKS: u32 = 3;
const BY_MASKS_WITH_ALPHA: u32 = 6;
const MASKS_OF_SIXTEEN: [u32; 4] = [0x7c00, 0x03e0, 0x001f, 0];
const MASKS_OF_THIRTY_TWO: [u32; 4] = [0x00ff_0000, 0xff00, 0xff, 0];

pub(crate) enum StoredRows {
    Signs(u32),
    Runs(u32),
    Colours,
    Masks { width: usize, masks: [u32; 4] },
}

pub(crate) struct BitmapHead<'a> {
    pub(crate) size: PictureSize,
    pub(crate) reflections: &'static [Reflection],
    pub(crate) stored: StoredRows,
    pub(crate) palette: Vec<[u8; 3]>,
    pub(crate) rows: &'a [u8],
}

struct Bitmap<'a> {
    bytes: &'a [u8],
    length: usize,
}

struct BitmapShape {
    size: PictureSize,
    reflections: &'static [Reflection],
    bits: u32,
    packing: u32,
}

impl Bitmap<'_> {
    fn half(&self, place: usize) -> Result<u32, ConvertFault> {
        let held = self.bytes.get(place..).and_then(|rest| rest.first_chunk::<2>()).ok_or_else(cut_header)?;
        Ok(u32::from(u16::from_le_bytes(*held)))
    }

    fn whole(&self, place: usize) -> Result<u32, ConvertFault> {
        let held = self.bytes.get(place..).and_then(|rest| rest.first_chunk::<4>()).ok_or_else(cut_header)?;
        Ok(u32::from_le_bytes(*held))
    }

    fn shape(&self) -> Result<BitmapShape, ConvertFault> {
        if self.length == FIRST_HEAD {
            let size = PictureSize::of(self.half(18)?, self.half(20)?)?;
            return Ok(BitmapShape { size, reflections: FROM_BELOW, bits: self.half(24)?, packing: UNCOMPRESSED });
        }
        if self.length < LEAST_HEAD {
            return Err(unsupported(format!("a bitmap with a header of {} bytes", self.length)));
        }
        let (width, height) = (self.whole(18)?.cast_signed(), self.whole(22)?.cast_signed());
        let size = PictureSize::of(u32::try_from(width).unwrap_or(0), height.unsigned_abs())?;
        let reflections = if height < 0 { &[] } else { FROM_BELOW };
        Ok(BitmapShape { size, reflections, bits: self.half(28)?, packing: self.whole(30)? })
    }

    fn masks(&self, shape: &BitmapShape) -> Result<[u32; 4], ConvertFault> {
        if shape.packing == UNCOMPRESSED {
            return Ok(if shape.bits == 16 { MASKS_OF_SIXTEEN } else { MASKS_OF_THIRTY_TWO });
        }
        let alpha = self.length >= HEAD_WITH_ALPHA || shape.packing == BY_MASKS_WITH_ALPHA;
        Ok([self.whole(54)?, self.whole(58)?, self.whole(62)?, if alpha { self.whole(66)? } else { 0 }])
    }

    fn palette(&self, bits: u32, packing: u32) -> Result<Vec<[u8; 3]>, ConvertFault> {
        let every = 1_usize.unbounded_shl(bits).min(MOST_COLOURS);
        let start = FILE_HEAD.saturating_add(self.length);
        if self.length == FIRST_HEAD {
            let held = self.bytes.get(start..).unwrap_or_default().as_chunks::<3>().0;
            return Ok(held.iter().take(every).map(|[blue, green, red]| [*red, *green, *blue]).collect());
        }
        let masks = if self.length < HEAD_WITH_MASKS && packing == BY_MASKS { 12 } else { 0 };
        let said = at(self.whole(46)?);
        let count = if said == 0 { every } else { said.min(every) };
        let held = self.bytes.get(start.saturating_add(masks)..).unwrap_or_default().as_chunks::<4>().0;
        Ok(held.iter().take(count).map(|[blue, green, red, _]| [*red, *green, *blue]).collect())
    }
}

impl<'a> BitmapHead<'a> {
    pub(crate) fn of(bytes: &'a [u8]) -> Result<Self, ConvertFault> {
        let mut bitmap = Bitmap { bytes, length: 0 };
        bitmap.length = at(bitmap.whole(FILE_HEAD)?);
        let start = at(bitmap.whole(ROWS_PLACE)?);
        let shape = bitmap.shape()?;
        let stored = match (shape.bits, shape.packing) {
            (bits @ (1 | 4 | 8), UNCOMPRESSED) => StoredRows::Signs(bits),
            (8, RUNS_OF_EIGHT) => StoredRows::Runs(8),
            (4, RUNS_OF_FOUR) => StoredRows::Runs(4),
            (24, UNCOMPRESSED) => StoredRows::Colours,
            (16, UNCOMPRESSED | BY_MASKS | BY_MASKS_WITH_ALPHA) => {
                StoredRows::Masks { width: 2, masks: bitmap.masks(&shape)? }
            }
            (32, UNCOMPRESSED | BY_MASKS | BY_MASKS_WITH_ALPHA) => {
                StoredRows::Masks { width: 4, masks: bitmap.masks(&shape)? }
            }
            (bits, packing) => {
                return Err(unsupported(format!("a bitmap of {bits} bits a pixel with compression {packing}")));
            }
        };
        let listed = matches!(stored, StoredRows::Signs(_) | StoredRows::Runs(_));
        let palette = if listed { bitmap.palette(shape.bits, shape.packing)? } else { Vec::new() };
        let rows = bytes.get(start..).unwrap_or_default();
        Ok(Self { size: shape.size, reflections: shape.reflections, stored, palette, rows })
    }
}
