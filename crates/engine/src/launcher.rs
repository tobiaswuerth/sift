use std::sync::Arc;

use sift_encode::reader::PageWorker;
use sift_encode::worker::Program;
use sift_encode::{PageReader, WorkerFault, WorkerPatience};
use sift_model::reading_folder::ReadingFolder;

pub trait ReaderLauncher: Send + Sync {
    fn launch(
        &self,
        program: &Program,
        model: &ReadingFolder,
        patience: &WorkerPatience,
    ) -> Result<Arc<dyn PageReader>, WorkerFault>;
}

impl<F> ReaderLauncher for F
where
    F: Fn(&Program, &ReadingFolder, &WorkerPatience) -> Result<Arc<dyn PageReader>, WorkerFault> + Send + Sync,
{
    fn launch(
        &self,
        program: &Program,
        model: &ReadingFolder,
        patience: &WorkerPatience,
    ) -> Result<Arc<dyn PageReader>, WorkerFault> {
        self(program, model, patience)
    }
}

pub fn start_reader(
    program: &Program,
    model: &ReadingFolder,
    patience: &WorkerPatience,
) -> Result<Arc<dyn PageReader>, WorkerFault> {
    Ok(Arc::new(PageWorker::start(program, model, patience)?))
}
