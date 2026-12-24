use std::path::{Path, PathBuf};

use sift_core::time::{Clock, Deadline};
use sift_encode::reader::PageWorker;
use sift_encode::worker::Program;
use sift_model::package::{Package, Trust};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_testkit::programs::MODEL_WORKER;
use sift_testkit::runtime::library;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::{Tested, patient, said};

#[test]
fn a_program_is_started_as_a_reader_of_pages_and_says_why_it_is_none() -> Tested {
    let folder = tempfile::tempdir()?;
    let lies = packaged(folder.path(), TinyModel::Qwen3)?;
    let clock: std::sync::Arc<dyn Clock> = std::sync::Arc::new(SystemClock::default());
    let deadline = Deadline::within(clock.as_ref(), std::time::Duration::from_secs(30));
    let package = Package::open(&Disk::from(clock), &lies, Trust::Contents, deadline)?;
    let library = library().ok_or("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`")?;
    let started = |path: PathBuf| {
        let program = Program { runtime: library.parent().map(Path::to_path_buf), ..Program::new(path) };
        said(PageWorker::start(&program, &package, &lies, &patient()))
    };
    let missing = started(PathBuf::from("definitely-not-a-program-sift")).ok_or("a program that is not there")?;
    assert!(missing.contains("definitely-not-a-program-sift") && missing.contains("could not be reached"), "{missing}");
    let embeds = started(MODEL_WORKER.found()?);
    let reason = "the worker's model reads no pages: start it with the package of a reading model";
    assert_eq!(embeds.as_deref(), Some(reason));
    Ok(())
}
