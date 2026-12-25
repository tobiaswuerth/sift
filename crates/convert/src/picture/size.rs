use sift_core::num::at;
use sift_proto::page::MOST_PIXELS;

use crate::drawing::{TOO_NARROW, largest};
use crate::fault::ConvertFault;

const MOST_SIDE: u32 = 1 << 20;
const MOST_READ_PIXELS: u64 = 1 << 29;
pub(crate) const MOST_DECODED: u64 = 384 << 20;
const MOST_PIXELS_PASSED: u64 = 1 << 31;
const TOO_OFTEN: &str = "is unpacked in too many passes over its pixels: save it anew";
const TOO_MANY_READ: &str = "holds more pixels than are read at once: save it smaller";
const NO_AREA: &str = "is less than one pixel wide or high";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PictureSize {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl PictureSize {
    pub(crate) fn of(width: u32, height: u32) -> Result<Self, ConvertFault> {
        let size = Self { width, height };
        if width == 0 || height == 0 {
            return Err(ConvertFault::Refused(NO_AREA.to_owned()));
        }
        if width.max(height) > MOST_SIDE || size.pixels() > MOST_READ_PIXELS {
            return Err(too_large());
        }
        Ok(size)
    }

    pub(crate) fn within(self, bytes_of_a_pixel: u64) -> Result<Self, ConvertFault> {
        check_memory(self.pixels().saturating_mul(bytes_of_a_pixel)).map(|()| self)
    }

    pub(crate) fn pixels(self) -> u64 {
        u64::from(self.width).saturating_mul(u64::from(self.height))
    }

    pub(crate) fn line(self) -> usize {
        at(self.width)
    }

    pub(crate) fn fitted(self, longest: u16) -> Result<Self, ConvertFault> {
        let longer = self.width.max(self.height);
        let most = u16::try_from(longer).map_or(longest, |longer| longer.min(longest));
        let side = largest(most, |side| self.shrunk(side).pixels() <= u64::from(MOST_PIXELS));
        let fitted = self.shrunk(side);
        if fitted.pixels() == 0 { Err(ConvertFault::Refused(TOO_NARROW.to_owned())) } else { Ok(fitted) }
    }

    fn shrunk(self, longest: u16) -> Self {
        let longer = u64::from(self.width.max(self.height));
        let shown = |side: u32| {
            let twice = u64::from(side).saturating_mul(u64::from(longest)).saturating_mul(2).saturating_add(longer);
            u32::try_from(twice.checked_div(longer.saturating_mul(2)).unwrap_or(0)).unwrap_or(side)
        };
        Self { width: shown(self.width), height: shown(self.height) }
    }
}

pub(crate) fn check_memory(bytes: u64) -> Result<(), ConvertFault> {
    if bytes > MOST_DECODED { Err(too_large()) } else { Ok(()) }
}

pub(crate) fn check_passes(pixels: u64) -> Result<(), ConvertFault> {
    if pixels > MOST_PIXELS_PASSED { Err(ConvertFault::Refused(TOO_OFTEN.to_owned())) } else { Ok(()) }
}

pub(crate) fn too_large() -> ConvertFault {
    ConvertFault::Refused(TOO_MANY_READ.to_owned())
}
