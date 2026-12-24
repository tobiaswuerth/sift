use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_fetch::fetch::{Fetching, Places, present};
use sift_fetch::progress::Silent;
use sift_fetch::unfetched::Unfetched;
use sift_model::package::{Package, Trust};
use sift_model::unfit::Unfit;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::memory::{Memory, fail_a_read};

use crate::support::{CHECKING, Meddled, PATIENCE, Stocked, Tried, fetched, listed_in, opens_at, stocked};

const SLOW_READ: Duration = Duration::from_secs(4);

struct Slow {
    clock: Arc<Ticking>,
    files: Disk,
}

fn slow() -> Slow {
    let clock = Arc::new(Ticking::default());
    clock.tick(SLOW_READ);
    let lent: Arc<dyn Clock> = Arc::<Ticking>::clone(&clock);
    Slow { clock, files: Disk::from(lent) }
}

impl Slow {
    fn fetching<'a>(&'a self, stock: &'a Stocked, server: &'a Meddled<'a>, checking: Duration) -> Fetching<'a> {
        Fetching {
            files: &self.files,
            transport: server,
            clock: self.clock.as_ref(),
            places: Places { shelf: &stock.packages, staging: &stock.staging },
            patience: PATIENCE,
            checking,
        }
    }
}

#[test]
fn a_package_whose_check_takes_longer_than_a_stalled_server_is_waited_for_is_placed() -> Tried<()> {
    let stock = stocked()?;
    let slow = slow();
    let server = Meddled::over(&stock.depot, |_| None);
    assert_eq!(fetched(&slow.fetching(&stock, &server, CHECKING), &stock.entry(), &mut Silent), Ok(stock.place()));
    assert_eq!(listed_in(&stock, &stock.place())?, stock.top());
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    Ok(())
}

#[test]
fn a_package_that_cannot_be_read_in_time_stays_in_place_and_the_fault_is_told() -> Tried<()> {
    let stock = stocked()?;
    assert_eq!(stock.fetch(&stock.depot), Ok(stock.place()));
    let slow = slow();
    let brief = Duration::from_secs(1);
    let late =
        Package::open(&slow.files, &stock.place(), Trust::Contents, Deadline::within(slow.clock.as_ref(), brief));
    let Some(Unfit::Unreadable(failure)) = late.err() else { return Err("the package was read in time".into()) };
    assert_eq!(failure.to_string().split(" passed ").nth(1), Some("its deadline"));
    let server = Meddled::over(&stock.depot, |_| None);
    let refused = fetched(&slow.fetching(&stock, &server, brief), &stock.entry(), &mut Silent);
    assert_eq!(refused, Err(Unfetched::Stored(failure)));
    assert_eq!(server.heard(), Vec::<String>::new());
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    Ok(())
}

pub(crate) struct Veiled<'a> {
    pub(crate) inner: &'a dyn Files,
    pub(crate) under: PathBuf,
    pub(crate) failure: Failure,
    pub(crate) first: AtomicBool,
}

impl Veiled<'_> {
    fn hides(&self, path: &Path) -> bool {
        path.starts_with(&self.under) && self.first.swap(false, Ordering::SeqCst)
    }
}

impl Space for Veiled<'_> {}

impl Files for Veiled<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        if self.hides(path) {
            return Err(self.failure.clone());
        }
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        if self.hides(path) {
            return Err(self.failure.clone());
        }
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

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

#[test]
fn a_package_that_another_fetch_placed_before_the_lock_was_taken_is_returned_without_asking() -> Tried<()> {
    let stock = stocked()?;
    assert_eq!(stock.fetch(&stock.depot), Ok(stock.place()));
    let failure = Failure::Missing(stock.place());
    let veiled = Veiled { inner: &stock.files, under: stock.place(), failure, first: AtomicBool::new(true) };
    let server = Meddled::over(&stock.depot, |_| None);
    assert_eq!(fetched(&stock.fetching_over(&server, &veiled), &stock.entry(), &mut Silent), Ok(stock.place()));
    assert_eq!(server.heard(), Vec::<String>::new());
    assert!(!veiled.first.load(Ordering::SeqCst));
    Ok(())
}

struct Full<'a> {
    inner: &'a dyn Files,
    full: PathBuf,
}

struct Refusing(PathBuf);

impl Draft for Refusing {
    fn append(&mut self, _bytes: &[u8]) -> Result<(), Failure> {
        Err(Failure::Refused { path: self.0.clone(), reason: "no room".to_owned() })
    }

    fn seal(self: Box<Self>) -> Result<(), Failure> {
        Ok(())
    }
}

impl Space for Full<'_> {}

impl Files for Full<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        if path == self.full {
            return Ok(Box::new(Refusing(path.to_owned())));
        }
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

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

#[test]
fn a_write_that_fails_keeps_the_bytes_already_held_for_the_next_run() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let bytes = stock.depot.bytes(target.name)?;
    let front = bytes.get(..bytes.len() / 2).ok_or("a file of one byte")?;
    let first = stock.stage().join(format!("{}.part0", target.name));
    let second = stock.stage().join(format!("{}.part1", target.name));
    stock.files.write(&first, front)?;
    let full = Full { inner: &stock.files, full: second.clone() };
    let server = Meddled::over(&stock.depot, |_| None);
    let refused = fetched(&stock.fetching_over(&server, &full), &stock.entry(), &mut Silent);
    assert_eq!(refused, Err(Unfetched::Stored(Failure::Refused { path: second, reason: "no room".to_owned() })));
    assert_eq!(stock.files.length(&first)?, u64::try_from(front.len())?);
    Ok(())
}

#[test]
fn a_package_with_a_damaged_file_counts_as_not_there_and_one_that_may_not_be_read_as_a_fault() -> Tried<()> {
    let stock = stocked()?;
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&stock.clock);
    let deadline = Deadline::within(clock.as_ref(), CHECKING);
    let memory = Memory::from(clock);
    for file in stock.entry().files {
        memory.write(&stock.source.join(file.name), &stock.depot.bytes(file.name)?)?;
    }
    let judged = || present(&memory, &stock.source, Trust::Name, deadline);
    assert_eq!(judged(), Ok(true));
    let recipe = stock.source.join("package.json");
    fail_a_read(&memory.faults, "package.json", Failure::Damaged(recipe.clone()));
    assert_eq!(judged(), Ok(false));
    fail_a_read(&memory.faults, "package.json", Failure::Denied(recipe.clone()));
    assert_eq!(judged(), Err(Unfetched::Stored(Failure::Denied(recipe))));
    Ok(())
}
