use std::io;
use std::path::{Path, PathBuf};

use sift_infer::room::GpuAsked;
use sift_start::SEARCH_PATH;

#[cfg(windows)]
const fn library_name() -> &'static str {
    "onnxruntime.dll"
}

#[cfg(not(windows))]
const fn library_name() -> &'static str {
    "libonnxruntime.so.1.32.0"
}

#[derive(Clone)]
pub(crate) struct RuntimePlace {
    pub(crate) program: PathBuf,
    pub(crate) library: PathBuf,
    pub(crate) providers: PathBuf,
    pub(crate) runtime: Option<PathBuf>,
    pub(crate) libraries: Option<PathBuf>,
    pub(crate) gpu: GpuAsked,
}

pub(crate) struct WorkerSurroundings {
    pub(crate) program: PathBuf,
    pub(crate) searched: Vec<PathBuf>,
    pub(crate) gpu: GpuAsked,
}

impl WorkerSurroundings {
    pub(crate) fn located(self, runtime: Option<&Path>, libraries: Option<&Path>) -> io::Result<RuntimePlace> {
        let Self { program, searched, gpu } = self;
        let beside = program.parent().unwrap_or_else(|| Path::new("."));
        let own = runtime.unwrap_or(beside).to_owned();
        let given = |library: PathBuf, providers: PathBuf| {
            let (runtime, libraries) = (runtime.map(Path::to_path_buf), libraries.map(Path::to_path_buf));
            RuntimePlace { program: program.clone(), library, providers, runtime, libraries, gpu }
        };
        let Some(folder) = libraries else { return Ok(given(own.join(library_name()), own)) };
        if !searched.iter().any(|sought| sought == folder) {
            let folder = folder.display();
            let unsought =
                format!("the system does not search {folder} for libraries: put it into {SEARCH_PATH} first");
            return Err(io::Error::new(io::ErrorKind::InvalidInput, unsought));
        }
        let brought = folder.join(library_name());
        let library = if brought.is_file() { brought } else { own.join(library_name()) };
        Ok(given(library, folder.to_owned()))
    }
}
