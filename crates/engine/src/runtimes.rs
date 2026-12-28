use std::path::{Path, PathBuf};

use sift_model::libraries::ModelRoute;
use sift_model::supplied::folders;

use crate::fault::Fault;
use crate::home::{Home, RUNTIMES};

const ON_A_CARD: [ModelRoute; 2] = [ModelRoute::TensorRt, ModelRoute::Rtx];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerFolders {
    pub runtime: Option<PathBuf>,
    pub libraries: Option<PathBuf>,
}

pub fn supplied(home: &Home, route: ModelRoute) -> Result<Option<PathBuf>, Fault> {
    let runtimes = home.folder.join(RUNTIMES);
    let lying = home.files.list(&runtimes)?;
    Ok(folders(route).into_iter().find(|name| lying.contains(name)).map(|name| runtimes.join(name)))
}

fn runtime_of(home: &Home, named: Option<&Path>) -> Result<Option<PathBuf>, Fault> {
    named.map_or_else(|| supplied(home, ModelRoute::Cpu), |folder| Ok(Some(folder.to_owned())))
}

pub fn brought(home: &Home) -> Result<Option<ModelRoute>, Fault> {
    if let Some(set) = home.read()?.route {
        return Ok(Some(set));
    }
    for route in ON_A_CARD {
        if supplied(home, route)?.is_some() {
            return Ok(Some(route));
        }
    }
    Ok(supplied(home, ModelRoute::Cpu)?.map(|_| ModelRoute::Cpu))
}

pub fn worker_folders(home: &Home) -> Result<WorkerFolders, Fault> {
    let named = home.read()?.runtime;
    let runtime = runtime_of(home, named.as_deref())?;
    let on_a_card = brought(home)?.filter(|route| *route != ModelRoute::Cpu);
    let libraries = on_a_card.map(|route| supplied(home, route)).transpose()?.flatten();
    Ok(WorkerFolders { runtime, libraries })
}
