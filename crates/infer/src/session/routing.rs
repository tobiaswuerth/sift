use std::path::PathBuf;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::package::{Device as PackageDevice, Package};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;

use super::scanning::{contexts, engines_folder, kernels_folder};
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

pub(super) fn tensorrt(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let folder = engines_folder(package);
    let graphs = contexts(&folder)?.into_iter().map(|graph| GraphPlace { graph, record: None });
    let tried = try_graphs(graphs, |place| open_engine(runtime, package, place));
    let rejection = Breakdown::Engines { folder, refused: tried.refused };
    tried.session.ok_or(rejection)
}

pub(super) fn rtx(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let folder = kernels_folder(package);
    let held = GraphPlace { graph: folder.join(CONTEXT_FILE), record: None };
    let found = held.graph.is_file().then_some(held).into_iter();
    let kept = try_graphs(found, |place| open_on(runtime, package, RTX_PLAN, place));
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

fn open_engine(runtime: &Runtime, package: &Package, place: &GraphPlace) -> Result<Session, Breakdown> {
    let deadline = Deadline::within(runtime.clock.as_ref(), RECORD_PATIENCE);
    let rung = Rung::beside(runtime.files.as_ref(), &place.graph, deadline).map_err(Breakdown::Unrecorded)?;
    let longest = package.formula().longest_row();
    if rung.tokens < longest {
        let what = format!("says rows of {} tokens, where a row of this model holds up to {longest}", rung.tokens);
        return Err(Breakdown::Unrecorded(Unfit::Record(what)));
    }
    open_on(runtime, package, RoutePlan { rows: Some(rung.rows), ..TENSORRT_PLAN }, place)
}

fn open_on(runtime: &Runtime, package: &Package, plan: RoutePlan, place: &GraphPlace) -> Result<Session, Breakdown> {
    let kernels = kernels_folder(package);
    let shaping = Shaping {
        threads: runtime.threads,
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
