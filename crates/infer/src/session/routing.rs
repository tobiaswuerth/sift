use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::package::{Device as PackageDevice, Package};
use sift_model::rung::{Rung, roomy};
use sift_model::trial::EngineTrial;
use sift_model::unfit::Unfit;

use super::rungs::{pass_over, taken_engine};
use super::scanning::{contexts, engines_folder, kernels_folder};
use super::sparing::{GpuRoom, RoomFound};
use super::{
    Breakdown, CONTEXT_FILE, CPU_PLAN, EngineRefusal, RTX_PLAN, RoutePlan, Runtime, Session, Shaping, TENSORRT_PLAN,
    commit, fault, session_builder,
};
use crate::profile::{Compiler, profile};

const RECORD_PATIENCE: Duration = Duration::from_secs(10);

struct GraphPlace {
    graph: PathBuf,
    record: Option<PathBuf>,
}

struct Attempted {
    session: Option<Session>,
    refused: Vec<EngineRefusal>,
}

fn try_graphs(
    graphs: impl Iterator<Item = GraphPlace>,
    open: impl Fn(&GraphPlace) -> Result<Session, Breakdown>,
) -> Attempted {
    let mut refused = Vec::new();
    for place in graphs {
        match open(&place) {
            Ok(session) => return Attempted { session: Some(session), refused },
            Err(failure) => refused.push(EngineRefusal { path: place.graph, failure }),
        }
    }
    Attempted { session: None, refused }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum EngineTurn {
    Usual(u32),
    Crowding(u64),
    Unsized,
}

pub(super) fn tensorrt(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let folder = engines_folder(package);
    let mut held = contexts(&folder)?;
    let found = runtime.room.as_ref().filter(|_| !held.is_empty()).and_then(GpuRoom::found);
    held.sort_by_cached_key(|graph| turn(runtime, package, graph, found).unwrap_or(EngineTurn::Unsized));
    let graphs = held.into_iter().map(|graph| GraphPlace { graph, record: None });
    let tried = try_graphs(graphs, |place| open_engine(runtime, package, place, found.map(|found| found.free)));
    taken_engine(runtime, folder, tried.session, tried.refused)
}

pub(super) fn engine_at(runtime: &Runtime, package: &Package, context: &Path) -> Result<Session, Breakdown> {
    open_engine(runtime, package, &GraphPlace { graph: context.to_owned(), record: None }, None)
}

pub(super) fn rtx(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let folder = kernels_folder(package);
    let held = GraphPlace { graph: folder.join(CONTEXT_FILE), record: None };
    let found = held.graph.is_file().then_some(held).into_iter();
    let kept = try_graphs(found, |place| open_on(runtime, package, RTX_PLAN, place));
    pass_over(runtime, &engines_folder(package), &kept.refused);
    kept.session.is_none().then(|| runtime.files.erase(&folder)).transpose().map_err(fault)?;
    let graph = package.files(PackageDevice::Gpu).graph;
    let fresh = GraphPlace { graph, record: Some(folder) };
    kept.session.map_or_else(|| open_on(runtime, package, RTX_PLAN, &fresh), Ok)
}

pub(super) fn cpu(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let place = GraphPlace { graph: package.files(PackageDevice::Cpu).graph, record: None };
    let tried = try_graphs(std::iter::once(place), |place| open_on(runtime, package, CPU_PLAN, place));
    settled(tried)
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

fn needed(runtime: &Runtime, package: &Package, graph: &Path, rung: Rung) -> Result<u64, Breakdown> {
    let deadline = Deadline::within(runtime.clock.as_ref(), RECORD_PATIENCE);
    let trial = EngineTrial::beside(runtime.files.as_ref(), graph, deadline).map_err(Breakdown::Unrecorded)?;
    Ok(trial.map_or_else(|| rung.needs(package.formula().kind), EngineTrial::needs))
}

fn turn(runtime: &Runtime, package: &Package, graph: &Path, found: Option<RoomFound>) -> Result<EngineTurn, Breakdown> {
    let rung = sized(runtime, package, graph)?;
    let needs = needed(runtime, package, graph, rung)?;
    let crowds = found.is_some_and(|found| found.crowded(needs));
    Ok(if crowds { EngineTurn::Crowding(needs) } else { EngineTurn::Usual(rung.turn(package.formula().kind)) })
}

fn open_engine(
    runtime: &Runtime,
    package: &Package,
    place: &GraphPlace,
    free: Option<u64>,
) -> Result<Session, Breakdown> {
    let rung = sized(runtime, package, &place.graph)?;
    let needs = needed(runtime, package, &place.graph, rung)?;
    free.map_or(Ok(()), |free| roomy(needs, free)).map_err(Breakdown::Roomless)?;
    open_on(runtime, package, RoutePlan { rows: Some(rung.rows), ..TENSORRT_PLAN }, place)
}

fn open_on(runtime: &Runtime, package: &Package, plan: RoutePlan, place: &GraphPlace) -> Result<Session, Breakdown> {
    let kernels = kernels_folder(package);
    let shaping = Shaping {
        record: place.record.as_deref(),
        kernels: &kernels,
        profile: profile(package.formula(), Compiler::Rtx),
    };
    let builder = session_builder(runtime, plan, shaping)?;
    commit(package, plan, builder, &place.graph)
}

fn settled(tried: Attempted) -> Result<Session, Breakdown> {
    let Some(session) = tried.session else {
        let missing = Breakdown::Runtime("no graph was tried".to_owned());
        return Err(tried.refused.into_iter().next_back().map_or(missing, |refusal| refusal.failure));
    };
    Ok(session)
}
