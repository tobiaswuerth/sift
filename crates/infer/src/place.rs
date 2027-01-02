use std::io;
use std::path::{Path, PathBuf};

use sift_model::supplied::{providers_folder, runtime_library};
use sift_start::SEARCH_PATH;

#[derive(Clone)]
pub(crate) struct RuntimePlace {
    pub(crate) library: PathBuf,
    pub(crate) providers: PathBuf,
}

pub(crate) struct WorkerSurroundings {
    pub(crate) program: PathBuf,
    pub(crate) searched: Vec<PathBuf>,
}

impl WorkerSurroundings {
    pub(crate) fn located(self, runtime: Option<&Path>, libraries: Option<&Path>) -> io::Result<RuntimePlace> {
        let Self { program, searched } = self;
        let library = runtime_library(libraries, runtime, &program, Path::is_file);
        let providers = providers_folder(libraries, runtime, &program).to_owned();
        let Some(folder) = libraries else { return Ok(RuntimePlace { library, providers }) };
        if !searched.iter().any(|sought| sought == folder) {
            let folder = folder.display();
            let unsought =
                format!("the system does not search {folder} for libraries: put it into {SEARCH_PATH} first");
            return Err(io::Error::new(io::ErrorKind::InvalidInput, unsought));
        }
        Ok(RuntimePlace { library, providers })
    }
}
