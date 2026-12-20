use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::loaded::Loaded;
use sift_model::published::Published;
use sift_store::disk::{Disk, SystemClock};
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel, write};
use tempfile::TempDir;

pub(crate) const WIDTH: usize = 16;

fn opened(folder: &Path) -> Result<Published, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    Ok(Published::open(&Disk::new(clock), folder, deadline)?)
}

pub(crate) fn model(kind: TinyModel, pooled: Pooled) -> Result<(TempDir, Published, Loaded), Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind, pooled)?;
    let (package, loaded) = load(folder.path())?;
    Ok((folder, package, loaded))
}

pub(crate) fn load(folder: &Path) -> Result<(Published, Loaded), Box<dyn Error>> {
    let package = opened(folder)?;
    let loaded = Loaded::load(&package)?;
    Ok((package, loaded))
}

pub(crate) fn row(seeded: &mut Seeded, words: u64) -> Result<Vec<u32>, std::num::TryFromIntError> {
    let inner = (0..words).map(|_| u32::try_from(seeded.below(30).saturating_add(3)));
    let inner = inner.collect::<Result<Vec<u32>, _>>()?;
    Ok([vec![1], inner, vec![2]].concat())
}

pub(crate) fn apart(left: &[f32], right: &[f32]) -> f32 {
    let spread = left.iter().zip(right).map(|(one, other)| (one - other).abs());
    spread.fold(0.0, |most, gap| if gap.is_nan() { f32::INFINITY } else { most.max(gap) })
}
