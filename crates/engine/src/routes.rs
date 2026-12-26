use std::iter::once;
use std::path::{Path, PathBuf};

use sift_model::libraries::ModelRoute;
use sift_model::supplied::folders;

use crate::fault::Fault;
use crate::home::{Home, RUNTIMES};

pub(crate) struct Routed<W> {
    pub(crate) worker: W,
    pub(crate) note: Option<String>,
}

struct Passed {
    route: ModelRoute,
    why: String,
}

fn told(set: ModelRoute, passed: &[Passed]) -> String {
    let each = passed.iter().map(
        |Passed { route, why }| {
            if *route == set { why.clone() } else { format!("{}: {why}", route.word()) }
        },
    );
    each.collect::<Vec<String>>().join("; ")
}

pub(crate) fn supplied(home: &Home, route: ModelRoute) -> Result<Option<PathBuf>, Fault> {
    let runtimes = home.folder.join(RUNTIMES);
    let lying = home.files.list(&runtimes)?;
    Ok(folders(route).into_iter().find(|name| lying.contains(name)).map(|name| runtimes.join(name)))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerFolders {
    pub runtime: Option<PathBuf>,
    pub libraries: Option<PathBuf>,
}

pub(crate) fn runtime_of(home: &Home, named: Option<&Path>) -> Result<Option<PathBuf>, Fault> {
    named.map_or_else(|| supplied(home, ModelRoute::Cpu), |folder| Ok(Some(folder.to_owned())))
}

pub(crate) fn libraries_of(home: &Home, named: Option<&Path>, route: ModelRoute) -> Result<Option<PathBuf>, Fault> {
    let own = route == ModelRoute::Cpu && named.is_some();
    if own { Ok(None) } else { supplied(home, route) }
}

pub fn worker_folders(home: &Home, route: ModelRoute) -> Result<WorkerFolders, Fault> {
    let named = home.read()?.runtime;
    let runtime = runtime_of(home, named.as_deref())?;
    Ok(WorkerFolders { runtime, libraries: libraries_of(home, named.as_deref(), route)? })
}

pub(crate) fn routed<W>(
    set: ModelRoute,
    start: &dyn Fn(ModelRoute) -> Result<Option<W>, Fault>,
) -> Result<Routed<W>, Fault> {
    let mut passed = Vec::new();
    for route in once(set).chain(set.slower()) {
        match start(route) {
            Ok(Some(worker)) => {
                let stepped = !passed.is_empty();
                let note =
                    stepped.then(|| format!("set to {}, runs on {}: {}", set.word(), route.word(), told(set, &passed)));
                return Ok(Routed { worker, note });
            }
            Ok(None) => {}
            Err(fault) if set == ModelRoute::Cpu => return Err(fault),
            Err(fault) => passed.push(Passed { route, why: fault.to_string() }),
        }
    }
    Err(Fault::Failed(format!("set to {}, runs on no route: {}", set.word(), told(set, &passed))))
}
