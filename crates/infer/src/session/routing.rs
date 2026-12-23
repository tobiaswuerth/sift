use std::path::{Path, PathBuf};

use sift_model::package::{Device as PackageDevice, Package};

use super::scanning::{contexts, engines_folder};
use super::{
    Breakdown, CONTEXT_FILE, EngineRefusal, RTX_FOLDER, RoutePlan, Runtime, Session, Shaping, commit, fault,
    session_builder,
};
use crate::profile::{Compiler, profile};

struct GraphPlace {
    graph: PathBuf,
    cache: Option<PathBuf>,
}

struct Attempted {
    session: Option<Session>,
    refused: Vec<EngineRefusal>,
}

pub(super) fn attempt(runtime: &Runtime, package: &Package, plan: RoutePlan) -> Result<Session, Breakdown> {
    match plan.course {
        super::Course::Context => context(runtime, package, plan),
        super::Course::Rtx => rtx(runtime, package, plan),
        super::Course::Cpu => cpu(runtime, package, plan),
    }
}

fn try_graphs(
    runtime: &Runtime,
    package: &Package,
    plan: RoutePlan,
    graphs: impl Iterator<Item = GraphPlace>,
) -> Attempted {
    let mut refused = Vec::new();
    for place in graphs {
        match open_on(runtime, package, plan, &place.graph, place.cache.as_deref()) {
            Ok(session) => return Attempted { session: Some(session), refused },
            Err(failure) => refused.push(EngineRefusal { path: place.graph, failure }),
        }
    }
    Attempted { session: None, refused }
}

fn context(runtime: &Runtime, package: &Package, plan: RoutePlan) -> Result<Session, Breakdown> {
    let folder = engines_folder(package);
    let graphs = contexts(&folder)?.into_iter().map(|graph| GraphPlace { graph, cache: None });
    let tried = try_graphs(runtime, package, plan, graphs);
    let rejection = Breakdown::Engines { folder, refused: tried.refused };
    tried.session.ok_or(rejection)
}

fn rtx(runtime: &Runtime, package: &Package, plan: RoutePlan) -> Result<Session, Breakdown> {
    let folder = engines_folder(package).join(RTX_FOLDER);
    let context = folder.join(CONTEXT_FILE);
    let held = context.is_file().then_some(GraphPlace { graph: context, cache: None });
    let kept = try_graphs(runtime, package, plan, held.into_iter());
    kept.session.is_none().then(|| runtime.files.erase(&folder)).transpose().map_err(fault)?;
    let graph = package.files(PackageDevice::Gpu).graph;
    kept.session.map_or_else(|| open_on(runtime, package, plan, &graph, Some(&folder)), Ok)
}

fn cpu(runtime: &Runtime, package: &Package, plan: RoutePlan) -> Result<Session, Breakdown> {
    let place = GraphPlace { graph: package.files(PackageDevice::Cpu).graph, cache: None };
    let tried = try_graphs(runtime, package, plan, std::iter::once(place));
    settled(tried)
}

fn open_on(
    runtime: &Runtime,
    package: &Package,
    plan: RoutePlan,
    graph: &Path,
    cache: Option<&Path>,
) -> Result<Session, Breakdown> {
    let shaping = Shaping { threads: runtime.threads, cache, profile: profile(package.formula(), Compiler::Rtx) };
    let builder = session_builder(&runtime.environment, &runtime.library, plan, shaping)?;
    commit(package, plan, builder, graph)
}

fn settled(tried: Attempted) -> Result<Session, Breakdown> {
    let Some(session) = tried.session else {
        let missing = Breakdown::Runtime("no graph was tried".to_owned());
        return Err(tried.refused.into_iter().next_back().map_or(missing, |refusal| refusal.failure));
    };
    Ok(session)
}
