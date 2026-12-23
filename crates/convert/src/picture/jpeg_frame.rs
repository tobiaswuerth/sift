use crate::fault::ConvertFault;
use crate::picture::refusal::{undecoded, unsupported};
use crate::picture::size::PictureSize;
use crate::picture::turning::{EXIF_NAME, Reflection, recorded};

const MARKER: u8 = 0xff;
const JPEG_START: [u8; 2] = [MARKER, 0xd8];
const NO_FRAME: &str = "its JPEG has no frame";
const TWO_FRAMES: &str = "its JPEG has two frames";
const BYTES_OF_A_COLOUR: u64 = 3;
const BYTES_OF_A_COEFFICIENT: u64 = 2;

pub(crate) struct JpegFrame {
    pub(crate) size: PictureSize,
    pub(crate) reflections: &'static [Reflection],
    parts: u8,
    in_one_scan: bool,
}

struct JpegPart<'a> {
    mark: u8,
    held: &'a [u8],
    rest: &'a [u8],
}

struct FrameHead<'a> {
    coding: u8,
    held: &'a [u8],
}

impl JpegFrame {
    pub(crate) fn of(bytes: &[u8]) -> Result<Self, ConvertFault> {
        let mut rest = bytes.strip_prefix(&JPEG_START).ok_or_else(|| undecoded(NO_FRAME))?;
        let (mut frame, mut exif) = (None, None);
        while let Some(part) = next(rest) {
            match part.mark {
                mark if starts_frame(mark) && frame.is_some() => return Err(undecoded(TWO_FRAMES)),
                mark if starts_frame(mark) => frame = Some(FrameHead { coding: mark, held: part.held }),
                0xe1 if part.held.starts_with(EXIF_NAME) => exif = Some(part.held),
                0xda => return frame.map_or_else(|| Err(undecoded(NO_FRAME)), |frame| frame.told(part.held, exif)),
                _ => {}
            }
            rest = part.rest;
        }
        Err(undecoded(NO_FRAME))
    }

    pub(crate) const fn is_gray(&self) -> bool {
        self.parts == 1
    }

    pub(crate) fn bytes_of_a_pixel(&self) -> u64 {
        let shown = if self.is_gray() { 1 } else { BYTES_OF_A_COLOUR };
        let kept = BYTES_OF_A_COEFFICIENT.saturating_mul(u64::from(self.parts));
        if self.in_one_scan { shown } else { shown.saturating_add(kept) }
    }
}

impl FrameHead<'_> {
    fn told(&self, scan: &[u8], exif: Option<&[u8]>) -> Result<JpegFrame, ConvertFault> {
        let coded = match self.coding {
            0xc0..=0xc2 => None,
            0xc3 => Some("a JPEG packed without loss"),
            0xc5..=0xc7 => Some("a JPEG in layers"),
            _ => Some("a JPEG packed by arithmetic coding"),
        };
        if let Some(coded) = coded {
            return Err(unsupported(coded));
        }
        let Some([bits, high, low, wide, narrow, parts]) = self.held.first_chunk::<6>() else {
            return Err(undecoded(NO_FRAME));
        };
        if *bits != 8 {
            return Err(unsupported(format!("samples of {bits} bits")));
        }
        let sides = [[*wide, *narrow], [*high, *low]].map(|side| u32::from(u16::from_be_bytes(side)));
        Ok(JpegFrame {
            size: PictureSize::of(sides[0], sides[1])?,
            reflections: recorded(exif),
            parts: *parts,
            in_one_scan: self.coding != 0xc2 && scan.first() == Some(parts),
        })
    }
}

const fn starts_frame(mark: u8) -> bool {
    matches!(mark, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf)
}

fn next(bytes: &[u8]) -> Option<JpegPart<'_>> {
    let mut rest = bytes;
    loop {
        let start = rest.iter().position(|byte| *byte == MARKER)?;
        let after = rest.get(start..)?;
        let end = after.iter().position(|byte| *byte != MARKER)?;
        let (mark, after) = after.get(end..)?.split_first()?;
        match mark {
            0xd9 => return None,
            0x00 | 0x01 | 0xd0..=0xd8 => rest = after,
            mark => {
                let length = usize::from(u16::from_be_bytes(*after.first_chunk::<2>()?));
                return Some(JpegPart { mark: *mark, held: after.get(2..length)?, rest: after.get(length..)? });
            }
        }
    }
}
