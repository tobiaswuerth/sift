use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_encode::reader::PageWorker;
use sift_encode::worker::Program;
use sift_model::package::Trust;
use sift_model::reading_folder::ReadingFolder;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_testkit::programs::MODEL_WORKER;
use sift_testkit::reading_models::{describer_stub, lay_stubs, lines_stub};
use sift_testkit::runtime::library;

use crate::{Tested, patient, said};

enum Stub {
    Lines,
    Describer,
}

struct Lectern {
    folder: tempfile::TempDir,
    clock: Arc<dyn Clock>,
}

impl Lectern {
    fn new() -> Result<Self, std::io::Error> {
        Ok(Self { folder: tempfile::tempdir()?, clock: Arc::new(SystemClock::default()) })
    }

    fn files(&self) -> Disk {
        Disk::from(Arc::clone(&self.clock))
    }

    fn model(&self) -> Result<ReadingFolder, Box<dyn std::error::Error>> {
        let deadline = Deadline::within(self.clock.as_ref(), Duration::from_secs(30));
        Ok(ReadingFolder::open(&self.files(), self.folder.path(), Trust::Contents, deadline)?)
    }
}

fn program(path: PathBuf) -> Result<Program, Box<dyn std::error::Error>> {
    let library = library().ok_or("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`")?;
    Ok(Program { runtime: library.parent().map(Path::to_path_buf), ..Program::new(path) })
}

#[test]
fn a_reader_of_pages_that_cannot_start_says_why() -> Tested {
    let lectern = Lectern::new()?;
    lay_stubs(&lectern.files(), lectern.folder.path(), "one")?;
    let model = lectern.model()?;
    let started = |path: PathBuf| -> Result<String, Box<dyn std::error::Error>> {
        Ok(said(PageWorker::start(&program(path)?, &model, &patient())).ok_or("a refusal")?)
    };
    let missing = started(PathBuf::from("definitely-not-a-program-sift"))?;
    assert!(missing.contains("definitely-not-a-program-sift") && missing.contains("could not be reached"), "{missing}");
    let torn = started(MODEL_WORKER.found()?)?;
    assert!(torn.contains("layout.onnx"), "{torn}");
    Ok(())
}

#[test]
fn a_reader_of_pages_is_started_with_every_part_that_its_folder_holds() -> Tested {
    for part in [Stub::Lines, Stub::Describer] {
        let lectern = Lectern::new()?;
        lay_stubs(&lectern.files(), lectern.folder.path(), "one")?;
        let laid = match part {
            Stub::Lines => lines_stub(&lectern.files(), lectern.folder.path(), "one")?,
            Stub::Describer => describer_stub(&lectern.files(), lectern.folder.path(), "one")?,
        };
        let refusal = said(PageWorker::start(&program(MODEL_WORKER.found()?)?, &lectern.model()?, &patient()));
        let refusal = refusal.ok_or("a refusal")?;
        let named = laid.file_name().ok_or("the package has a name")?.to_string_lossy();
        assert!(refusal.contains(named.as_ref()), "{named}: {refusal}");
    }
    Ok(())
}
