use std::error::Error;
use std::fs;
use std::path::Path;

use sift_store::files::Files;

use crate::reader::{ReaderFake, pictured};

const SCAN_SIDE: usize = 4;
const SCAN_PIXEL_BYTES: usize = 3;
const HEAD_BYTES: u32 = 54;
const DESCRIBED_BYTES: u32 = 40;
const BITMAP_ROW_STEP: usize = 4;
const HALVED_SIDE: usize = 32;
const PIXEL_BITS: u16 = 24;
const ONE_PLACE: usize = 1;

#[must_use]
pub fn one_by_one() -> ReaderFake {
    ReaderFake::with(ONE_PLACE)
}

pub fn copy_folder(files: &dyn Files, folder: &Path) -> Result<(), Box<dyn Error>> {
    for held in fs::read_dir(folder)? {
        let path = held?.path();
        if path.is_dir() {
            copy_folder(files, &path)?;
        } else {
            files.write(&path, &fs::read(&path)?)?;
        }
    }
    Ok(())
}

fn bitmap(side: usize, pixels: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
    let stride = side.saturating_mul(SCAN_PIXEL_BYTES);
    let padding = stride.next_multiple_of(BITMAP_ROW_STEP).saturating_sub(stride);
    let mut body = Vec::new();
    for row in pixels.chunks(stride).rev() {
        for pixel in row.chunks(SCAN_PIXEL_BYTES) {
            body.extend(pixel.iter().rev());
        }
        body.extend(std::iter::repeat_n(0, padding));
    }
    let (side, length) = (u32::try_from(side)?, u32::try_from(body.len())?);
    let mut written = b"BM".to_vec();
    for number in [HEAD_BYTES.saturating_add(length), 0, HEAD_BYTES, DESCRIBED_BYTES, side, side] {
        written.extend(number.to_le_bytes());
    }
    written.extend(1_u16.to_le_bytes());
    written.extend(PIXEL_BITS.to_le_bytes());
    for number in [0, length, 0, 0, 0, 0] {
        written.extend(number.to_le_bytes());
    }
    written.extend(body);
    Ok(written)
}

pub fn scanned(file: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    bitmap(SCAN_SIDE, pictured(file, 1)?.pixels())
}

pub fn half_black() -> Result<Vec<u8>, Box<dyn Error>> {
    let half = HALVED_SIDE.saturating_mul(HALVED_SIDE).saturating_mul(SCAN_PIXEL_BYTES).div_euclid(2);
    bitmap(HALVED_SIDE, &[vec![0; half], vec![u8::MAX; half]].concat())
}
