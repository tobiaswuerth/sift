use std::iter::once;
use std::path::{Path, PathBuf};

use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::engines::{ENGINE_PLAN, PACKAGE_ENGINES, sized};
use crate::formula::Purpose;
use crate::package::kind_stated;
use crate::rung::{ENGINE_RECORD, Rung};
use crate::trial::EngineTrial;
use crate::unfit::Unfit;

struct EngineNeed {
    turn: u64,
    bytes: u64,
}

fn rungs(files: &dyn Files, package: &Path) -> Result<Vec<PathBuf>, Failure> {
    let engines = package.join(PACKAGE_ENGINES);
    let mut found = Vec::new();
    for gpu in files.list(&engines)?.iter().map(|name| engines.join(name)) {
        found.extend(files.list(&gpu)?.iter().filter(|name| sized(name)).map(|name| gpu.join(name)));
    }
    Ok(found)
}

fn planned(files: &dyn Files, rung: &Path) -> Result<u64, Failure> {
    let parts = files.list(rung)?.into_iter().filter(|name| !name.contains('.')).map(|part| rung.join(part));
    let mut planned = 0_u64;
    for folder in once(rung.to_owned()).chain(parts) {
        match files.length(&folder.join(ENGINE_PLAN)) {
            Err(Failure::Missing(_)) => {}
            length => planned = planned.saturating_add(length?),
        }
    }
    Ok(planned)
}

fn need(files: &dyn Files, rung: &Path, kind: Option<Purpose>, deadline: Deadline) -> Result<EngineNeed, Unfit> {
    let record = rung.join(ENGINE_RECORD);
    let measured = EngineTrial::beside(files, &record, deadline)?.map(EngineTrial::needs);
    let Some(kind) = kind else {
        let bytes = measured.map_or_else(|| planned(files, rung), Ok)?;
        return Ok(EngineNeed { turn: u64::MAX.saturating_sub(bytes), bytes });
    };
    let size = Rung::beside(files, &record, deadline)?;
    Ok(EngineNeed { turn: u64::from(size.turn(kind)), bytes: measured.unwrap_or_else(|| size.needs(kind)) })
}

pub fn usual_need(files: &dyn Files, package: &Path, deadline: Deadline) -> Result<u64, Unfit> {
    let stated = kind_stated(files, package, deadline)?;
    let kind = [Purpose::Embedding, Purpose::Ranking].into_iter().find(|kind| kind.word() == stated);
    let mut usual: Option<EngineNeed> = None;
    for rung in rungs(files, package)? {
        let found = need(files, &rung, kind, deadline)?;
        if usual.as_ref().is_none_or(|held| found.turn < held.turn) {
            usual = Some(found);
        }
    }
    Ok(usual.map_or(0, |held| held.bytes))
}
