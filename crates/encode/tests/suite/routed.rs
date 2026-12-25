use std::path::PathBuf;

use sift_encode::worker::{Program, Worker};
use sift_model::libraries::ModelRoute;
use sift_testkit::programs::MODEL_WORKER;

use crate::{Tested, opened, package_folder, patient};

#[test]
fn a_worker_is_told_its_route_and_finds_the_libraries_of_its_folder_first() -> Tested {
    let (root, package) = opened(None)?;
    let folder = package_folder(&root, &package);
    let shelf = tempfile::tempdir()?;
    let started = |route: ModelRoute, libraries: Option<PathBuf>, runtime: PathBuf| {
        let searched = std::env::var_os("PATH");
        let program =
            Program { route, libraries, searched, runtime: Some(runtime), ..Program::new(MODEL_WORKER.found()?) };
        let refused = Worker::start(&program, &package, &folder, &patient()).err();
        Ok::<_, Box<dyn std::error::Error>>(refused.ok_or("a worker that has no library")?.to_string())
    };
    let bare = tempfile::tempdir()?;
    let said = started(ModelRoute::Rtx, Some(shelf.path().to_owned()), bare.path().to_owned())?;
    let named = format!("the runtime library {}", shelf.path().display());
    assert!(said.starts_with(&named) && said.contains("nv_tensorrt_rtx"), "{said}");
    let beside = started(ModelRoute::TensorRt, None, bare.path().to_owned())?;
    let own = format!("the runtime library {}", bare.path().display());
    assert!(beside.starts_with(&own) && beside.contains("providers_tensorrt"), "{beside}");
    Ok(())
}

#[test]
fn a_worker_takes_the_bytes_it_is_told_to_leave_free() -> Tested {
    let (root, package) = opened(None)?;
    let folder = package_folder(&root, &package);
    let bare = tempfile::tempdir()?;
    let started = |spare: u64| {
        let runtime = Some(bare.path().to_owned());
        let program = Program { runtime, spare, ..Program::new(MODEL_WORKER.found()?) };
        let refused = Worker::start(&program, &package, &folder, &patient()).err();
        Ok::<_, Box<dyn std::error::Error>>(refused.ok_or("a worker that has no library")?.to_string())
    };
    let alone = started(0)?;
    assert!(alone.contains("the runtime library "), "{alone}");
    assert_eq!([started(1)?, started(u64::MAX)?], [alone.clone(), alone]);
    Ok(())
}
