use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sift_encode::worker::Program;
use sift_encode::{PageReader, WorkerFault, WorkerPatience};
use sift_model::reading_folder::ReadingFolder;
use sift_proto::reading::{ReadingPlaces, SCAN_LONGEST};
use sift_store::files::Files;

use crate::reader::{ReaderFake, pictured};

const SCAN_SIDE: usize = 3;
const SCAN_PIXEL_BYTES: usize = 3;
const HEAD_BYTES: u32 = 54;
const DESCRIBED_BYTES: u32 = 40;
const ROW_PADDING: [u8; 3] = [0; 3];
const PIXEL_BITS: u16 = 24;
const ONE_PLACE: ReadingPlaces = ReadingPlaces { count: 1, longest: SCAN_LONGEST };

#[must_use]
pub fn one_by_one() -> ReaderFake {
    ReaderFake::with(ONE_PLACE)
}

pub fn started(
    fake: Arc<ReaderFake>,
    count: Arc<AtomicUsize>,
) -> impl Fn(&Program, &ReadingFolder, &WorkerPatience) -> Result<Arc<dyn PageReader>, WorkerFault> + Send + Sync {
    move |_, model, patience| {
        count.fetch_add(1, Ordering::SeqCst);
        fake.become_model(model.name());
        let worker = fake.worker(patience).map_err(|error| WorkerFault::Ended(error.to_string()))?;
        let reader: Arc<dyn PageReader> = Arc::new(worker);
        Ok(reader)
    }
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

pub fn scanned(file: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let picture = pictured(file, 1)?;
    let rows: Vec<&[u8]> = picture.pixels().chunks(SCAN_SIDE.saturating_mul(SCAN_PIXEL_BYTES)).rev().collect();
    let mut body = Vec::new();
    for row in rows {
        for pixel in row.chunks(SCAN_PIXEL_BYTES) {
            body.extend(pixel.iter().rev());
        }
        body.extend(ROW_PADDING);
    }
    let (side, length) = (u32::try_from(SCAN_SIDE)?, u32::try_from(body.len())?);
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
