use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::rung::Rung;

use super::{Breakdown, CONTEXT_FILE, Runtime};

const RUNG_PATIENCE: Duration = Duration::from_secs(10);

pub(crate) fn engine_rung(runtime: &Runtime, rung: &Path) -> Result<Rung, Breakdown> {
    let deadline = Deadline::within(runtime.clock.as_ref(), RUNG_PATIENCE);
    Rung::beside(runtime.files.as_ref(), &rung.join(CONTEXT_FILE), deadline).map_err(Breakdown::Unrecorded)
}

pub(crate) fn context_of(rung: &Path, part: &str) -> PathBuf {
    rung.join(part).join(CONTEXT_FILE)
}
