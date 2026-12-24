use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Clock;
use sift_engine::call::Wait;
use sift_engine::config::ModelChoice;
use sift_engine::engine::{Engine, Options};
use sift_engine::home::Home;
use sift_engine::reply::{Detail, PagesWaiting, Synced};
use sift_testkit::clock::{Still, until};
use sift_testkit::memory::Memory;
use sift_testkit::reader::{PageLot, ReaderFake, page_name, whole};
use sift_testkit::scan::{copy_folder, one_by_one, scanned, started};
use sift_testkit::tiny::{TinyModel, packaged};

use crate::rig::{Rig, Unplugged, converter_program, options, status, sync};

pub(crate) struct Scans {
    pub(crate) rig: Rig,
    pub(crate) fake: Arc<ReaderFake>,
    pub(crate) started: Arc<AtomicUsize>,
}

pub(crate) struct Remembered {
    pub(crate) scans: Scans,
    pub(crate) files: Arc<Memory>,
}

pub(crate) fn text_of(file: &str) -> String {
    format!("The text of {file}")
}

impl Scans {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        let fake = Arc::new(one_by_one());
        Ok(Self { rig: Rig::new()?, fake, started: Arc::default() })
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

    pub(crate) fn answer_all(&self, files: &[&str], held: &[String]) -> Result<(), Box<dyn Error>> {
        for file in files {
            if held.contains(&page_name(file, 1)) {
                continue;
            }
            self.lot(file, PageLot::Read(whole(&text_of(file))))?;
        }
        let_go(&self.fake, files);
        Ok(())
    }

    pub(crate) fn reader(&self) -> Result<ContentHash, Box<dyn Error>> {
        self.reader_of(TinyModel::Qwen3)
    }

    pub(crate) fn reader_of(&self, model: TinyModel) -> Result<ContentHash, Box<dyn Error>> {
        let folder = packaged(&self.rig.dir.path().join(format!("{model:?}")), model)?;
        self.rig.configure(|config| config.reader = ModelChoice::Package(folder.clone()))?;
        self.rig.name_of(&folder)
    }

    pub(crate) fn options(&self) -> Result<Options, Box<dyn Error>> {
        let mut chosen = options();
        chosen.converter = converter_program()?;
        chosen.launcher = Arc::new(started(Arc::clone(&self.fake), Arc::clone(&self.started)));
        Ok(chosen)
    }

    pub(crate) fn engine(&self) -> Result<Engine, Box<dyn Error>> {
        self.engine_with(self.options()?)
    }

    pub(crate) fn engine_with(&self, chosen: Options) -> Result<Engine, Box<dyn Error>> {
        Ok(Engine::open(self.rig.home.clone(), chosen, Arc::new(Unplugged))?)
    }
}

pub(crate) fn only(engine: &Engine, name: &str, wait: Wait) -> Result<Synced, Box<dyn Error>> {
    Ok(sync(engine, &[name], wait)?.pop().ok_or("one collection was synced")?)
}

pub(crate) fn detail(engine: &Engine, name: &str) -> Result<Detail, Box<dyn Error>> {
    let shown = status(engine)?.collections.into_iter().find(|detail| detail.described.name == name);
    Ok(shown.ok_or("the collection is shown")?)
}

pub(crate) fn waits(engine: &Engine, name: &str, wanted: impl Fn(&PagesWaiting) -> bool) {
    until(|| detail(engine, name).is_ok_and(|seen| wanted(&seen.pages.waiting)));
}

pub(crate) const A_SECOND: Duration = Duration::from_secs(1);
pub(crate) const A_TURN: Duration = Duration::from_mins(5);

pub(crate) fn remembered() -> Result<Remembered, Box<dyn Error>> {
    let mut scans = Scans::new()?;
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
