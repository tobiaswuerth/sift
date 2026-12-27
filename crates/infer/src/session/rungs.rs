use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::rung::{Rung, roomy};
use sift_model::trial::EngineTrial;

use super::scanning::{ENGINES, contexts};
use super::sparing::GpuRoom;
use super::wording::refusal_said;
use super::{Breakdown, CONTEXT_FILE, EngineRefusal, Runtime};
use crate::journal::Journal;

const RUNG_PATIENCE: Duration = Duration::from_secs(10);

#[must_use]
pub fn noting(runtime: &Runtime, journal: Journal) -> Runtime {
    Runtime { journal: Some(journal), ..runtime.clone() }
}

pub(super) fn pass_over(runtime: &Runtime, folder: &Path, refused: &[EngineRefusal]) {
    for refusal in refused {
        let said = format!("an engine was passed over: {}", refusal_said(folder, refusal));
        runtime.journal.iter().for_each(|journal| journal.note_run(&said));
    }
}

pub(super) fn taken_engine<T>(
    runtime: &Runtime,
    folder: PathBuf,
    opened: Option<T>,
    refused: Vec<EngineRefusal>,
) -> Result<T, Breakdown> {
    let passed = if opened.is_some() { refused.as_slice() } else { &[] };
    pass_over(runtime, &folder, passed);
    opened.ok_or(Breakdown::Engines { folder, refused })
}

pub(crate) fn engine_rung(runtime: &Runtime, rung: &Path) -> Result<Rung, Breakdown> {
    let deadline = Deadline::within(runtime.clock.as_ref(), RUNG_PATIENCE);
    Rung::beside(runtime.files.as_ref(), &rung.join(CONTEXT_FILE), deadline).map_err(Breakdown::Unrecorded)
}

pub(crate) fn context_of(rung: &Path, part: &str) -> PathBuf {
    rung.join(part).join(CONTEXT_FILE)
}

fn lacking(runtime: &Runtime, rung: &Path, free: u64) -> Result<u64, Breakdown> {
    let deadline = Deadline::within(runtime.clock.as_ref(), RUNG_PATIENCE);
    let context = rung.join(CONTEXT_FILE);
    let trial = EngineTrial::beside(runtime.files.as_ref(), &context, deadline).map_err(Breakdown::Unrecorded)?;
    Ok(trial.map(EngineTrial::needs).filter(|needs| roomy(*needs, free).is_err()).unwrap_or_default())
}

pub fn first_rung<T>(
    runtime: &Runtime,
    package: &Path,
    open: impl Fn(&Path) -> Result<T, Breakdown>,
) -> Result<T, Breakdown> {
    let folder = package.join(ENGINES);
    let mut rungs: Vec<PathBuf> = Vec::new();
    let held = contexts(&folder)?;
    for rung in held.iter().filter_map(|context| context.parent().and_then(Path::parent)) {
        if !rungs.iter().any(|known| known == rung) {
            rungs.push(rung.to_owned());
        }
    }
    let mut refused = Vec::new();
    let mut ordered = Vec::with_capacity(rungs.len());
    let found = runtime.room.as_ref().filter(|_| !rungs.is_empty()).and_then(GpuRoom::found);
    let beside = found.map_or(u64::MAX, |found| found.beside);
    for rung in rungs {
        match lacking(runtime, &rung, beside) {
            Ok(needs) => ordered.push((needs, rung)),
            Err(failure) => refused.push(EngineRefusal { path: rung, failure }),
        }
    }
    ordered.sort_by_key(|(needs, _)| *needs);
    let opened = ordered.into_iter().find_map(|(_, rung)| match open(&rung) {
        Ok(opened) => Some(opened),
        Err(failure) => {
            refused.push(EngineRefusal { path: rung, failure });
            None
        }
    });
    taken_engine(runtime, folder, opened, refused)
}
