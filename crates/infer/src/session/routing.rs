use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::package::{Device as PackageDevice, Package};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;

use super::opening::{PartSession, lies, named};
use super::{
    Breakdown, CONTEXT_FILE, CPU_PLAN, RTX_PLAN, RoutePlan, Runtime, Session, Shaping, TENSORRT_PLAN, commit,
    session_builder,
};
use crate::profile::{Compiler, profile};

const RECORD_PATIENCE: Duration = Duration::from_secs(10);

struct GraphPlace<'a> {
    graph: PathBuf,
    prepared: Option<&'a Path>,
    record: Option<&'a Path>,
}

pub(super) fn engine_at(runtime: &Runtime, package: &Package, context: &Path) -> Result<Session, Breakdown> {
    open_engine(runtime, package, &GraphPlace { graph: context.to_owned(), prepared: None, record: None })
}

pub(super) fn rtx(runtime: &Runtime, package: &Package, folder: &Path) -> Result<Session, Breakdown> {
    let context = folder.join(CONTEXT_FILE);
    let place = if lies(runtime, &context)? {
        GraphPlace { graph: context, prepared: Some(folder), record: None }
    } else {
        GraphPlace { graph: package.files(PackageDevice::Gpu).graph, prepared: Some(folder), record: Some(folder) }
    };
    open_on(runtime, package, RTX_PLAN, &place).map_err(|failure| named(&place.graph, failure))
}

pub(super) fn cpu(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let graph = package.files(PackageDevice::Cpu).graph;
    open_on(runtime, package, CPU_PLAN, &GraphPlace { graph, prepared: None, record: None })
}

fn sized(runtime: &Runtime, package: &Package, graph: &Path) -> Result<Rung, Breakdown> {
    let deadline = Deadline::within(runtime.clock.as_ref(), RECORD_PATIENCE);
    let rung = Rung::beside(runtime.files.as_ref(), graph, deadline).map_err(Breakdown::Unrecorded)?;
    let longest = package.formula().longest_row();
    if rung.tokens < longest {
        let what = format!("says rows of {} tokens, where a row of this model holds up to {longest}", rung.tokens);
        return Err(Breakdown::Unrecorded(Unfit::Record(what)));
    }
    Ok(rung)
}

fn open_engine(runtime: &Runtime, package: &Package, place: &GraphPlace<'_>) -> Result<Session, Breakdown> {
    let rung = sized(runtime, package, &place.graph)?;
    open_on(runtime, package, RoutePlan { rows: Some(rung.rows), ..TENSORRT_PLAN }, place)
}

fn open_on(
    runtime: &Runtime,
    package: &Package,
    plan: RoutePlan,
    place: &GraphPlace<'_>,
) -> Result<Session, Breakdown> {
    let shaping =
        Shaping { record: place.record, kernels: place.prepared, profile: profile(package.formula(), Compiler::Rtx) };
    let builder = session_builder(runtime, plan, shaping)?;
    commit(package, plan, PartSession::open(runtime, builder, &place.graph)?)
}
