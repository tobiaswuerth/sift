use std::path::PathBuf;

use sift_model::package::{Device as PackageDevice, Package};

use super::scanning::{contexts, engines_folder, kernels_folder};
use super::{
    Breakdown, CONTEXT_FILE, CPU_PLAN, EngineRefusal, RTX_FOLDER, RTX_PLAN, RoutePlan, Runtime, Session, Shaping,
    TENSORRT_PLAN, commit, fault, session_builder,
};
use crate::profile::{Compiler, profile};

struct GraphPlace {
    graph: PathBuf,
    record: Option<PathBuf>,
}

struct Attempted {
    session: Option<Session>,
    refused: Vec<EngineRefusal>,
}

fn try_graphs(
    runtime: &Runtime,
    package: &Package,
    plan: RoutePlan,
    graphs: impl Iterator<Item = GraphPlace>,
) -> Attempted {
    let mut refused = Vec::new();
    for place in graphs {
        match open_on(runtime, package, plan, &place) {
            Ok(session) => return Attempted { session: Some(session), refused },
            Err(failure) => refused.push(EngineRefusal { path: place.graph, failure }),
        }
    }
    Attempted { session: None, refused }
}

pub(super) fn tensorrt(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let folder = engines_folder(package);
    let rtx = folder.join(RTX_FOLDER);
    let engines = contexts(&folder)?.into_iter().filter(|graph| !graph.starts_with(&rtx));
    let graphs = engines.map(|graph| GraphPlace { graph, record: None });
    let tried = try_graphs(runtime, package, TENSORRT_PLAN, graphs);
    let rejection = Breakdown::Engines { folder, refused: tried.refused };
    tried.session.ok_or(rejection)
}

pub(super) fn rtx(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let folder = kernels_folder(package);
    let held = GraphPlace { graph: folder.join(CONTEXT_FILE), record: None };
    let kept = try_graphs(runtime, package, RTX_PLAN, held.graph.is_file().then_some(held).into_iter());
    kept.session.is_none().then(|| runtime.files.erase(&folder)).transpose().map_err(fault)?;
    let graph = package.files(PackageDevice::Gpu).graph;
    let fresh = GraphPlace { graph, record: Some(folder) };
    kept.session.map_or_else(|| open_on(runtime, package, RTX_PLAN, &fresh), Ok)
}

pub(super) fn cpu(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let place = GraphPlace { graph: package.files(PackageDevice::Cpu).graph, record: None };
    let tried = try_graphs(runtime, package, CPU_PLAN, std::iter::once(place));
    settled(tried)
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
