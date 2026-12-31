use std::cell::Cell;
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_cli::named::{Offering, hauled};
use sift_core::time::Clock;
use sift_engine::home::Home;
use sift_fetch::progress::{Arrived, Headway, Onlooker, Silent};
use sift_fetch::transport::{Arrival, Download, Served, Transport, Unreached};
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::depot::Depot;
use sift_testkit::tiny::{TinyModel, packaged};
use tempfile::TempDir;

use crate::mending::turned;
use crate::rig::Tested;

pub(crate) const OFFERED_NAME: &str = "tiny-offered";

pub(crate) type Serving = fn(&Depot, &Download<'_>) -> Result<Arrival, Unreached>;

struct Counterfeit {
    depot: Arc<Depot>,
    serving: Serving,
}

impl Transport for Counterfeit {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        (self.serving)(&self.depot, asked)
    }
}

pub(crate) struct Counter {
    made: Arc<TempDir>,
    _folder: TempDir,
    pub(crate) home: Home,
    built: PathBuf,
    pub(crate) depot: Arc<Depot>,
    pub(crate) dials: Cell<u32>,
}

impl Counter {
    fn stocked() -> Result<Self, Box<dyn Error>> {
        Self::holding(TinyModel::Qwen3, Purpose::Embedding)
    }

    pub(crate) fn holding(model: TinyModel, kind: Purpose) -> Result<Self, Box<dyn Error>> {
        let made = tempfile::tempdir()?;
        let built = packaged(made.path(), model)?;
        let depot = Depot::stocked(&built, OFFERED_NAME, kind)?;
        Self::over(Arc::new(made), built, Arc::new(depot))
    }

    pub(crate) fn elsewhere(&self) -> Result<Self, Box<dyn Error>> {
        Self::over(Arc::clone(&self.made), self.built.clone(), Arc::clone(&self.depot))
    }

    fn over(made: Arc<TempDir>, built: PathBuf, depot: Arc<Depot>) -> Result<Self, Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let files = Arc::new(Disk::from(Arc::clone(&clock)));
        let home = Home::new(&folder.path().join("home"), files, clock);
        Ok(Self { made, _folder: folder, home, built, depot, dials: Cell::new(0) })
    }

    pub(crate) fn dialled(&self, serving: Serving) -> Box<dyn Transport> {
        self.dials.set(self.dials.get().saturating_add(1));
        Box::new(Counterfeit { depot: Arc::clone(&self.depot), serving })
    }

    pub(crate) fn entries(&self) -> &[Provided] {
        std::slice::from_ref(self.depot.entry())
    }

    pub(crate) fn fetch(&self) -> Result<PathBuf, Unfetched> {
        let entry = self.depot.entry();
        let dial = || Ok(self.dialled(Depot::ask));
        let mut offering = Offering { entries: self.entries(), libraries: &[], dial: &dial, onlooker: &mut Silent };
        let mut haul = hauled(&self.home, &[], &[entry], &mut offering);
        haul.remove(entry.name).map_or_else(|| Ok(PathBuf::new()), |delivery| delivery.placed)
    }

    pub(crate) fn resting_place(&self) -> PathBuf {
        self.home.folder.join("packages").join(self.depot.entry().hash)
    }
}

#[test]
fn a_package_that_was_fetched_lies_whole_under_its_hash_and_is_not_asked_for_again() -> Tested {
    let counter = Counter::stocked()?;
    assert!(!counter.resting_place().try_exists()?);
    let placed = counter.fetch()?;
    let asked = counter.depot.asked();
    assert_eq!(placed, counter.resting_place());
    assert_eq!(asked.len(), counter.depot.entry().files.len());
    for pin in counter.depot.entry().files {
        assert_eq!(fs::read(placed.join(pin.name))?, fs::read(counter.built.join(pin.name))?);
    }
    assert_eq!((counter.fetch()?, counter.depot.asked()), (placed, asked));
    Ok(())
}

#[test]
fn a_host_that_cannot_be_dialled_fails_with_the_reason_it_gave() -> Tested {
    let counter = Counter::stocked()?;
    let dial = || Err(Unfetched::Rootless("no trusted root is known here".to_owned()));
    let mut offering = Offering { entries: counter.entries(), libraries: &[], dial: &dial, onlooker: &mut Silent };
    let said = "no trusted root is known here: give this machine trusted certificates, or copy the folder from the \
                sift home of a machine that has it to the same place here";
    let entry = counter.depot.entry();
    let failed = hauled(&counter.home, &[], &[entry], &mut offering).remove(entry.name).ok_or("an outcome")?;
    assert_eq!((failed.placed.map_err(|fault| fault.to_string()), failed.took), (Err(said.to_owned()), None));
    Ok(())
}

struct Dawdling {
    clock: Arc<Still>,
    heard: Vec<Headway>,
}

impl Onlooker for Dawdling {
    fn tell(&mut self, step: &Arrived<'_>) {
        self.clock.advance(Duration::from_secs(1));
        self.heard.push(step.headway);
    }
}

#[test]
fn a_delivery_says_how_long_it_took_whether_it_came_or_failed() -> Tested {
    let (served, refused): (Serving, Serving) = (Depot::ask, |_, _| Ok(turned(Served::Refused(404))));
    for (serving, ended) in [(served, Headway::Whole), (refused, Headway::Stopped)] {
        let (mut counter, clock) = (Counter::stocked()?, Arc::new(Still::default()));
        counter.home.clock = Arc::<Still>::clone(&clock);
        let dial = || {
            clock.advance(Duration::from_secs(3));
            Ok(counter.dialled(serving))
        };
        let mut onlooker = Dawdling { clock: Arc::clone(&clock), heard: Vec::new() };
        let mut offering =
            Offering { entries: counter.entries(), libraries: &[], dial: &dial, onlooker: &mut onlooker };
        let entry = counter.depot.entry();
        let delivery = hauled(&counter.home, &[], &[entry], &mut offering).remove(entry.name).ok_or("an outcome")?;
        assert_eq!((delivery.placed.is_ok(), onlooker.heard.pop()), (ended == Headway::Whole, Some(ended)));
        let arriving = u64::try_from(onlooker.heard.len())?;
        assert_eq!(delivery.took, Some(Duration::from_secs(arriving.saturating_add(3))));
    }
    Ok(())
}

#[test]
fn a_host_that_serves_a_changed_byte_is_refused_and_nothing_is_put_in_place() -> Tested {
    let counter = Counter::stocked()?;
    let name = counter.depot.entry().files.first().ok_or("a pinned file")?.name;
    let mut bytes = fs::read(counter.built.join(name))?;
    if let Some(first) = bytes.first_mut() {
        *first ^= 1;
    }
    fs::write(counter.built.join(name), bytes)?;
    let said = format!(
        "`{name}` did not arrive as it was published, and nothing was put in place: try again, or copy the folder from the \
         sift home of a machine that has it to the same place here"
    );
    assert_eq!(counter.fetch().map_err(|fault| fault.to_string()), Err(said));
    assert!(!counter.resting_place().try_exists()?);
    Ok(())
}
