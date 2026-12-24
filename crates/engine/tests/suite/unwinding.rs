use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_encode::Running;
use sift_engine::call::Wait;
use sift_engine::home::Home;
use sift_engine::model::{ModelSlot, Start, Stationed};
use sift_engine::reply::{ModelStatus, PagesReading, PagesWaiting, SyncPhase};
use sift_engine::starter::threaded;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::clock::Still;
use sift_testkit::lingering::{Leaving, Lingering};

use crate::rig::{PATIENCE, Tested, settled, status, sync};
use crate::scans::{Scans, only};

const FELL: &str = "the disk took its thread along";

struct Falling {
    inner: Disk,
    under: &'static str,
    armed: Arc<AtomicBool>,
}

impl Falling {
    fn meet(&self) {
        let named = thread::current().name().is_some_and(|name| name.starts_with(self.under));
        if named && self.armed.swap(false, Ordering::SeqCst) {
            std::panic::resume_unwind(Box::new(FELL));
        }
    }
}

impl Space for Falling {
    fn free(&self, folder: &Path) -> Result<u64, Failure> {
        self.inner.free(folder)
    }
}

impl Files for Falling {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.meet();
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

fn falling(under: &'static str) -> Result<(Scans, Arc<AtomicBool>), Box<dyn std::error::Error>> {
    let mut scans = Scans::new()?;
    let armed = Arc::new(AtomicBool::new(false));
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&scans.rig.clock);
    let files = Falling { inner: Disk::from(Arc::clone(&clock)), under, armed: Arc::clone(&armed) };
    scans.rig.home = Home::new(&scans.rig.home.folder, Arc::new(files), clock);
    Ok((scans, armed))
}

#[test]
fn a_sync_whose_thread_breaks_off_is_told_as_ended_and_the_next_one_finishes() -> Tested {
    let (scans, armed) = falling("sift-sync-")?;
    let folder = scans.rig.folder("notes", &[("a.md", "amber")])?;
    scans.rig.add("notes", &folder)?;
    let engine = scans.engine()?;
    armed.store(true, Ordering::SeqCst);
    let broken = only(&engine, "notes", Wait::Words)?;
    let why = format!("the work broke off: {FELL}");
    assert_eq!((broken.phase, broken.fault, broken.added), (SyncPhase::Done, Some(why), 0));
    settled(&engine);
    let last = status(&engine)?.collections.into_iter().next().and_then(|one| one.last).ok_or("a sync that ended")?;
    assert_eq!((last.phase, last.fault, last.added), (SyncPhase::Done, Some(format!("the work broke off: {FELL}")), 0));
    let whole = sync(&engine, &[], Wait::Words)?.into_iter().map(|one| (one.fault, one.added)).collect::<Vec<_>>();
    assert_eq!(whole, [(None, 1)]);
    Ok(())
}

#[test]
fn a_reading_whose_thread_breaks_off_is_told_as_ended_and_the_next_one_finishes() -> Tested {
    let (scans, armed) = falling("sift-reading")?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let engine = scans.engine()?;
    armed.store(true, Ordering::SeqCst);
    let broken = only(&engine, "scans", Wait::Pages)?;
    let why = format!("the work broke off: {FELL}");
    assert_eq!((broken.pages.reading, broken.fault), (PagesReading::Ended(why.clone()), Some(format!("pages: {why}"))));
    let whole = only(&engine, "scans", Wait::Pages)?;
    let done = PagesWaiting { documents: 0, pages: 0, reading: PagesReading::Idle };
    assert_eq!((whole.pages, whole.fault), (done, None));
    Ok(())
}

fn slot_of(
    clock: &Arc<Still>,
    start: impl Fn() -> Stationed<dyn Running> + Send + Sync + 'static,
) -> Arc<ModelSlot<dyn Running>> {
    let start: Start<dyn Running> = Arc::new(move || Ok(start()));
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(clock);
    ModelSlot::new(start, clock, threaded())
}

#[test]
fn a_model_whose_start_breaks_off_has_failed_and_loads_no_longer() -> Tested {
    let slot = slot_of(&Arc::default(), || std::panic::resume_unwind(Box::new(FELL)));
    let fault = slot.awaited(PATIENCE).ok_or("an answer in time")?.err().ok_or("a fault")?.to_string();
    let why = format!("the model did not start: the work broke off: {FELL}");
    assert!(fault.starts_with(&why), "{fault}");
    let ModelStatus::Failed(told) = slot.status() else { return Err("a failure is shown".into()) };
    assert!(told.starts_with(&why), "{told}");
    Ok(())
}

#[test]
fn a_model_that_breaks_off_as_it_is_let_go_says_so_and_is_started_anew_after_a_while() -> Tested {
    let (clock, leaving) = (Arc::new(Still::default()), Arc::new(Leaving::default()));
    leaving.allow();
    leaving.break_off(FELL);
    let lingering = Arc::clone(&leaving);
    let slot = slot_of(&clock, move || Stationed { model: Arc::new(Lingering::new(&lingering)), note: None });
    drop(slot.awaited(PATIENCE).ok_or("a model in time")??);
    slot.rest(Duration::ZERO);
    let ModelStatus::Failed(told) = slot.status() else { return Err("a failure is shown".into()) };
    assert!(told.starts_with(&format!("the model broke off as it was let go: the work broke off: {FELL}")), "{told}");
    clock.advance(Duration::from_secs(30));
    assert_eq!(slot.awaited(PATIENCE).map(|again| again.is_ok()), Some(true));
    Ok(())
}
