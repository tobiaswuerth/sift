use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::error::Error;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_engine::config::ModelChoice;
use sift_engine::engine::{Engine, Options};
use sift_engine::home::Home;
use sift_engine::page_reply::{PagesReading, PagesTold};
use sift_engine::reply::{Described, Detail, SyncPhase, Synced};
use sift_model::package::Trust;
use sift_model::reading_folder::ReadingFolder;
use sift_proto::worker::{ModelKind, WorkerOrder};
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::Fake;
use sift_testkit::memory::Memory;
use sift_testkit::pdfium;
use sift_testkit::reader::{PageLot, ReaderFake, whole};
use sift_testkit::reading_models::lay_stubs;
use sift_testkit::scan::{copy_folder, one_by_one, scanned};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::rig::{PATIENCE, Rig, Unplugged, Wait, converter_program, counting, host, listed, options, status, sync};
use sift_sync::{HeldBack, PagesEntered};

pub(crate) struct Scans {
    pub(crate) rig: Rig,
    pub(crate) fake: Arc<ReaderFake>,
    served: Serving,
    pub(crate) running: Arc<AtomicUsize>,
}

pub(crate) struct Remembered {
    pub(crate) scans: Scans,
    pub(crate) files: Arc<Memory>,
}

pub(crate) fn text_of(file: &str) -> String {
    format!("The text of {file}")
}

pub(crate) fn folder_of(scans: &Scans, model: &str) -> Result<ReadingFolder, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&scans.rig.clock);
    let (files, folder) = (Disk::from(Arc::clone(&clock)), scans.rig.dir.path().join("readers").join(model));
    lay_stubs(&files, &folder, model)?;
    scans.rig.configure(|config| config.reader = ModelChoice::Package(folder.clone()))?;
    let deadline = Deadline::within(clock.as_ref(), PATIENCE);
    Ok(ReadingFolder::open(&files, &folder, Trust::Contents, deadline)?)
}

pub(crate) fn read_out(scans: &Scans) {
    until(|| scans.running.load(Ordering::SeqCst) == 0);
}

fn scans_of(encoder: Fake) -> Result<Scans, Box<dyn Error>> {
    scans_on(encoder, |script| Serving::with("tok", script))
}

pub(crate) fn scans_on(
    encoder: Fake,
    raise: impl FnOnce(WorkerScript) -> io::Result<Serving>,
) -> Result<Scans, Box<dyn Error>> {
    let fake = Arc::new(one_by_one());
    let encoder = Arc::new(encoder);
    let script = WorkerScript { encoder, ranker: None, reader: Some(Arc::clone(&fake)) };
    let (rig, served) = (Rig::new()?, raise(script)?);
    host(&rig, &served);
    Ok(Scans { rig, fake, served, running: Arc::default() })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ModelOrder {
    Loaded(ModelKind),
    Unloaded,
}

pub(crate) fn model_orders(scans: &Scans) -> Vec<ModelOrder> {
    let told = |order: WorkerOrder| match order {
        WorkerOrder::Load(load) => Some(ModelOrder::Loaded(load.kind)),
        WorkerOrder::Unload { .. } => Some(ModelOrder::Unloaded),
        WorkerOrder::Hello { .. } | WorkerOrder::Call(_) | WorkerOrder::Turn { .. } | WorkerOrder::Bye => None,
    };
    scans.served.orders().into_iter().filter_map(told).collect()
}

pub(crate) fn readers_loaded(scans: &Scans) -> usize {
    let reading = |order: &WorkerOrder| matches!(order, WorkerOrder::Load(load) if load.kind == ModelKind::Reading);
    scans.served.orders().iter().filter(|order| reading(order)).count()
}

impl Scans {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        scans_of(Fake::new("m"))
    }

    pub(crate) fn collection(&self, name: &str, files: &[&str]) -> Result<PathBuf, Box<dyn Error>> {
        let folder = self.rig.folder(name, &[])?;
        for file in files {
            self.lot(file, PageLot::Read(whole(&text_of(file))))?;
            fs::write(folder.join(file), scanned(file)?)?;
        }
        self.rig.add(name, &folder)?;
        Ok(folder)
    }

    pub(crate) fn lot(&self, file: &str, lot: PageLot) -> Result<(), Box<dyn Error>> {
        self.fake.page(file, 1, lot)?;
        Ok(())
    }

    pub(crate) fn hold(&self, file: &str) -> Result<(), Box<dyn Error>> {
        self.lot(file, PageLot::Held(whole(&text_of(file))))
    }

    pub(crate) fn answer_all(&self, files: &[&str]) -> Result<(), Box<dyn Error>> {
        for file in files {
            self.lot(file, PageLot::Read(whole(&text_of(file))))?;
        }
        let_go(&self.fake, files);
        Ok(())
    }

    pub(crate) fn reader(&self) -> Result<ContentHash, Box<dyn Error>> {
        self.reader_of("one")
    }

    pub(crate) fn reader_of(&self, model: &str) -> Result<ContentHash, Box<dyn Error>> {
        Ok(folder_of(self, model)?.weights())
    }

    pub(crate) fn options(&self) -> Result<Options, Box<dyn Error>> {
        let mut chosen = options(&self.rig);
        chosen.converter = converter_program()?;
        chosen.starter = counting("sift-sync", Arc::clone(&self.running));
        Ok(chosen)
    }

    pub(crate) fn engine(&self) -> Result<Engine, Box<dyn Error>> {
        self.engine_with(self.options()?)
    }

    pub(crate) fn engine_with(&self, chosen: Options) -> Result<Engine, Box<dyn Error>> {
        Ok(Engine::open(self.rig.home.clone(), chosen, Arc::new(Unplugged))?)
    }
}

pub(crate) fn drawing_pdf(scans: &Scans) -> Result<Options, Box<dyn Error>> {
    let mut chosen = scans.options()?;
    let program = scans.rig.dir.path().join(chosen.converter.file_name().ok_or("a program")?);
    fs::copy(&chosen.converter, &program)?;
    let library = pdfium::library().ok_or("PDFIUM_DYLIB_PATH names no library")?;
    fs::copy(&library, program.with_file_name(format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}")))?;
    chosen.converter = program;
    Ok(chosen)
}

pub(crate) fn pdf_of(objects: Vec<String>) -> String {
    let numbered =
        (1..).zip(objects).map(|(number, object): (u32, String)| format!("{number} 0 obj\n{object}\nendobj\n"));
    format!("%PDF-1.4\n{}trailer\n<< /Root 1 0 R >>\n%%EOF\n", numbered.collect::<Vec<_>>().concat())
}

pub(crate) fn only(engine: &Engine, name: &str, wait: Wait) -> Result<Synced, Box<dyn Error>> {
    Ok(sync(engine, &[name], wait)?.pop().ok_or("one collection was synced")?)
}

pub(crate) fn detail(engine: &Engine, name: &str) -> Result<Detail, Box<dyn Error>> {
    let shown = status(engine)?.collections.into_iter().find(|detail| detail.described.name == name);
    Ok(shown.ok_or("the collection is shown")?)
}

pub(crate) fn waits(engine: &Engine, name: &str, wanted: impl Fn(&PagesTold) -> bool) {
    until(|| detail(engine, name).is_ok_and(|seen| wanted(&seen.pages.told)));
}

pub(crate) fn reading_alone(engine: &Engine) {
    let reads = |all: Vec<Described>| all.iter().any(|each| each.syncing == Some(SyncPhase::Pages));
    until(|| listed(engine).is_ok_and(reads));
}

pub(crate) const A_SECOND: Duration = Duration::from_secs(1);
pub(crate) const LOOKED_SOON: Duration = Duration::from_millis(20);

pub(crate) fn looking_soon(scans: &Scans) -> Result<Engine, Box<dyn Error>> {
    scans.engine_with(Options { look: LOOKED_SOON, ..scans.options()? })
}

pub(crate) fn until_pages_are_written(files: &Memory) {
    let layer = |path: &PathBuf| path.parent().is_some_and(|layers| layers.ends_with("pages"));
    until(|| files.faults.paths().iter().any(layer));
}

pub(crate) fn whole_pages(read: u64) -> PagesTold {
    PagesTold { entered: PagesEntered { read, cut: 0, refused: 0 }, ..PagesTold::default() }
}

pub(crate) fn held_scans(count: u64, reading: PagesReading) -> PagesTold {
    PagesTold { held: HeldBack { documents: count, pages_left: count }, reading, ..PagesTold::default() }
}

pub(crate) fn remembered() -> Result<Remembered, Box<dyn Error>> {
    remembering(Scans::new()?)
}

pub(crate) fn remembering(mut scans: Scans) -> Result<Remembered, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&scans.rig.clock);
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    scans.rig.home = Home::new(&scans.rig.home.folder, Arc::<Memory>::clone(&files), clock);
    scans.reader()?;
    copy_folder(files.as_ref(), scans.rig.dir.path())?;
    Ok(Remembered { scans, files })
}

pub(crate) fn let_go(fake: &ReaderFake, files: &[&str]) {
    for file in files {
        fake.let_go(file, 1);
    }
}
