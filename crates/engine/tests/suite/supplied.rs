use std::fs;
use std::path::PathBuf;

use sift_engine::home::RUNTIMES;
use sift_engine::runtimes::{WorkerFolders, brought, supplied, worker_folders};
use sift_model::libraries::ModelRoute;
use sift_model::supplied::folders;

use crate::rig::{Rig, Tested};

fn laid(rig: &Rig, route: ModelRoute) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let name = folders(route).into_iter().next().ok_or("a folder for the route")?;
    let folder = rig.home.folder.join(RUNTIMES).join(name);
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

#[test]
fn a_home_without_supplied_folders_brings_no_route_and_gives_a_worker_no_folder() -> Tested {
    let rig = Rig::new()?;
    assert_eq!(brought(&rig.home)?, None);
    assert_eq!(supplied(&rig.home, ModelRoute::Cpu)?, None);
    assert_eq!(worker_folders(&rig.home)?, WorkerFolders::default());
    Ok(())
}

#[test]
fn a_worker_is_given_the_runtime_that_is_named_or_supplied_and_the_libraries_supplied_for_a_card() -> Tested {
    let rig = Rig::new()?;
    let own = laid(&rig, ModelRoute::Cpu)?;
    assert_eq!(brought(&rig.home)?, Some(ModelRoute::Cpu));
    assert_eq!(worker_folders(&rig.home)?, WorkerFolders { runtime: Some(own.clone()), libraries: None });
    let libraries = laid(&rig, ModelRoute::TensorRt)?;
    assert_eq!(brought(&rig.home)?, Some(ModelRoute::TensorRt));
    assert_eq!(supplied(&rig.home, ModelRoute::TensorRt)?, Some(libraries.clone()));
    let both = WorkerFolders { runtime: Some(own), libraries: Some(libraries.clone()) };
    assert_eq!(worker_folders(&rig.home)?, both);
    let named = PathBuf::from("a-runtime-of-my-own");
    rig.configure(|config| config.runtime = Some(named.clone()))?;
    let beside = WorkerFolders { runtime: Some(named), libraries: Some(libraries) };
    assert_eq!(worker_folders(&rig.home)?, beside);
    rig.configure(|config| config.route = Some(ModelRoute::Cpu))?;
    assert_eq!(brought(&rig.home)?, Some(ModelRoute::Cpu));
    assert_eq!(worker_folders(&rig.home)?.libraries, None);
    rig.configure(|config| config.route = Some(ModelRoute::Rtx))?;
    assert_eq!(brought(&rig.home)?, Some(ModelRoute::Rtx));
    assert_eq!(worker_folders(&rig.home)?.libraries, None);
    Ok(())
}
