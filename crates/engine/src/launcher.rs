use std::path::Path;
use std::sync::Arc;

use sift_encode::reader::PageWorker;
use sift_encode::worker::Program;
use sift_encode::{PageReader, WorkerFault, WorkerPatience};
use sift_model::package::Package;

pub trait ReaderLauncher: Send + Sync {
    fn launch(
        &self,
        program: &Program,
        package: &Package,
        folder: &Path,
        patience: &WorkerPatience,
    ) -> Result<Arc<dyn PageReader>, WorkerFault>;
}

impl<F> ReaderLauncher for F
where
    F: Fn(&Program, &Package, &Path, &WorkerPatience) -> Result<Arc<dyn PageReader>, WorkerFault> + Send + Sync,
{
    fn launch(
        &self,
        program: &Program,
        package: &Package,
        folder: &Path,
        patience: &WorkerPatience,
    ) -> Result<Arc<dyn PageReader>, WorkerFault> {
        self(program, package, folder, patience)
    }
}

pub fn start_reader(
    program: &Program,
    package: &Package,
    folder: &Path,
    patience: &WorkerPatience,
) -> Result<Arc<dyn PageReader>, WorkerFault> {
    Ok(Arc::new(PageWorker::start(program, package, folder, patience)?))
}
