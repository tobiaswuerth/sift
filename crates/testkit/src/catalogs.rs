use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_store::catalog::{Entry, Exhausted, Trial};
use sift_store::container::Packed;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::layer::{HELD_AT_ONCE, LAYER_SPOOLS, LayerWriter};
use sift_store::manifest::Conversion;
use sift_store::sieve::{Probe, Sifting};
use sift_store::spool::Spool;

use crate::clock::Still;
use crate::memory::Memory;
use crate::seeded::Seeded;

pub fn encoded(entries: &[Entry]) -> Result<Packed, Failure> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let (files, path, deadline) = (Memory::from(clock), Path::new("layer"), Deadline::never());
    let spools = LAYER_SPOOLS.map(|tag| Spool::new(&files, PathBuf::from(tag)));
    let mut writer = LayerWriter::begin(files.create(path)?, spools, HELD_AT_ONCE, deadline)?;
    entries.iter().try_for_each(|entry| writer.add(entry.clone()))?;
    let imprint = writer.finish()?;
    Ok(Packed { bytes: files.read(path, 0, files.length(path)?, deadline)?, imprint })
}

#[must_use]
pub fn trial(seeded: &mut Seeded) -> Option<Trial> {
    let converter = Conversion { name: seeded.words(1), version: seeded.draw() };
    let exhausted = match seeded.below(4) {
        0 => return None,
        1 => None,
        2 => Some(Exhausted::Memory { bytes: seeded.draw() }),
        _ => Some(Exhausted::Patience { millis: seeded.draw() }),
    };
    Some(Trial { converter, exhausted })
}

#[must_use]
pub fn sifted<'a>(paths: impl ExactSizeIterator<Item = &'a str>) -> Vec<u8> {
    let mut sifting = Sifting::new(wide(paths.len()));
    paths.for_each(|path| sifting.add(&Probe::of(path)));
    sifting.finish()
}
