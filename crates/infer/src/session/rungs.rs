use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::rung::Rung;

use super::scanning::{ENGINES, contexts};
use super::{Breakdown, CONTEXT_FILE, EngineRefusal, Runtime};

const RUNG_PATIENCE: Duration = Duration::from_secs(10);

pub(crate) fn engine_rung(runtime: &Runtime, rung: &Path) -> Result<Rung, Breakdown> {
    let deadline = Deadline::within(runtime.clock.as_ref(), RUNG_PATIENCE);
    Rung::beside(runtime.files.as_ref(), &rung.join(CONTEXT_FILE), deadline).map_err(Breakdown::Unrecorded)
}

pub(crate) fn context_of(rung: &Path, part: &str) -> PathBuf {
    rung.join(part).join(CONTEXT_FILE)
}

pub fn first_rung<T>(package: &Path, open: impl Fn(&Path) -> Result<T, Breakdown>) -> Result<T, Breakdown> {
    let folder = package.join(ENGINES);
    let mut rungs: Vec<PathBuf> = Vec::new();
    let held = contexts(&folder)?;
    for rung in held.iter().filter_map(|context| context.parent().and_then(Path::parent)) {
        if !rungs.iter().any(|known| known == rung) {
            rungs.push(rung.to_owned());
        }
    }
    let mut refused = Vec::new();
    for rung in rungs {
        match open(&rung) {
            Ok(opened) => return Ok(opened),
            Err(failure) => refused.push(EngineRefusal { path: rung, failure }),
        }
    }
    Err(Breakdown::Engines { folder, refused })
}
