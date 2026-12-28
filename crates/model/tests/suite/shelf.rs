use std::path::{Path, PathBuf, absolute};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_model::checks::CheckRecords;
use sift_model::package::{Package, Trust};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::memory::{Memory, bytes_read, date};

use crate::parts::{ALL, Rig, Tested, formula, named, parts};

pub(crate) const NOW: Duration = Duration::from_hours(24);
pub(crate) const LONG_AGO: Duration = Duration::from_hours(1);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unkept {
    pub(crate) package: PathBuf,
    pub(crate) failure: Failure,
}

pub(crate) type Told = Arc<Mutex<Vec<Unkept>>>;

pub(crate) type Met<'a> = &'a (dyn Fn(&Path) + Sync);

pub(crate) struct Shelf {
    pub(crate) rig: Rig,
    pub(crate) records: CheckRecords,
    pub(crate) told: Told,
}

pub(crate) struct Kneading<'a> {
    pub(crate) inner: &'a Memory,
    pub(crate) stamped: AtomicBool,
    pub(crate) read: Met<'a>,
}

impl<'a> Kneading<'a> {
    pub(crate) const fn on_read(inner: &'a Memory, read: Met<'a>) -> Self {
        Self { inner, stamped: AtomicBool::new(false), read }
    }
}

impl Space for Kneading<'_> {
    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        self.stamped.store(true, Ordering::SeqCst);
        self.inner.changed(file)
    }
}

impl Files for Kneading<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let read = self.inner.read(path, from, length, deadline)?;
        if self.stamped.load(Ordering::SeqCst) {
            (self.read)(path);
        }
        Ok(read)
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

impl Shelf {
    pub(crate) fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let rig = Rig::new();
        rig.clock.advance(NOW);
        let (clock, told) = (Arc::clone(&rig.clock), Told::default());
        let telling = Arc::clone(&told);
        let records = CheckRecords {
            folder: absolute("checked")?,
            calendar: Arc::new(move || Duration::from_nanos(clock.now().nanos())),
            told: Box::new(move |package, failure| {
                locked(&telling).push(Unkept { package: package.to_owned(), failure: failure.clone() });
            }),
        };
        Ok(Self { rig, records, told })
    }

    pub(crate) fn holding(below: &str) -> Result<(Self, PathBuf), Box<dyn std::error::Error>> {
        let shelf = Self::new()?;
        let folder = shelf.put(below, &formula())?;
        Ok((shelf, folder))
    }

    pub(crate) fn put(&self, below: &str, formula: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let parts = parts(formula)?;
        let folder = absolute(below)?.join(named(&self.rig, &parts)?.to_string());
        for part in parts {
            self.rig.put(&folder.join(part.name), &part.bytes)?;
            self.date(&folder.join(part.name), LONG_AGO);
        }
        Ok(folder)
    }

    pub(crate) fn date(&self, file: &Path, at: Duration) {
        date(&self.rig.memory.faults, file, at);
    }

    pub(crate) fn check_in(
        &self,
        files: &dyn Files,
        folder: &Path,
        records: Option<&CheckRecords>,
    ) -> Result<(), Unfit> {
        let trust = records.map_or(Trust::Contents, Trust::Recorded);
        Package::open(files, folder, trust, self.rig.deadline()).map(drop)
    }

    pub(crate) fn check(&self, folder: &Path) -> Result<(), Unfit> {
        self.check_in(&self.rig.memory, folder, Some(&self.records))
    }

    pub(crate) fn read_by(&self, checked: impl FnOnce() -> Result<(), Unfit>) -> Result<u64, Unfit> {
        let before = bytes_read(&self.rig.memory.faults);
        checked()?;
        Ok(bytes_read(&self.rig.memory.faults).saturating_sub(before))
    }

    pub(crate) fn unchecked(&self, folder: &Path) -> Result<u64, Unfit> {
        self.read_by(|| Package::open(&self.rig.memory, folder, Trust::Name, self.rig.deadline()).map(drop))
    }
}

pub(crate) fn names_kept(shelf: &Shelf) -> Result<Vec<String>, Failure> {
    shelf.rig.memory.list(&shelf.records.folder)
}

pub(crate) fn only_record(shelf: &Shelf) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let kept = names_kept(shelf)?;
    let [record] = kept.as_slice() else { return Err(format!("not one record: {kept:?}").into()) };
    Ok(shelf.records.folder.join(record))
}

pub(crate) fn text_of(shelf: &Shelf, record: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let length = shelf.rig.memory.length(record)?;
    Ok(String::from_utf8(shelf.rig.memory.read(record, 0, length, shelf.rig.deadline())?)?)
}

pub(crate) fn listed_bytes(shelf: &Shelf, folder: &Path) -> Result<u64, Failure> {
    ALL.iter().map(|file| shelf.rig.memory.length(&folder.join(file))).sum()
}

pub(crate) fn assert_reads_whole(shelf: &Shelf, folder: &Path, why: &str) -> Tested {
    let least = shelf.unchecked(folder)?.saturating_add(listed_bytes(shelf, folder)?);
    let read = shelf.read_by(|| shelf.check(folder))?;
    assert!(read >= least, "{why}: {read} bytes were read, not {least}");
    Ok(())
}

pub(crate) fn assert_reads_the_record_alone(shelf: &Shelf, folder: &Path) -> Tested {
    let unchecked = shelf.unchecked(folder)?;
    let record = shelf.rig.memory.length(&only_record(shelf)?)?;
    assert_eq!(shelf.read_by(|| shelf.check(folder))?, unchecked.saturating_add(record));
    Ok(())
}

pub(crate) fn place_of(shelf: &Shelf, folder: &Path) -> PathBuf {
    shelf.records.folder.join(format!("{}.check", ContentHash::of(folder.as_os_str().as_encoded_bytes())))
}
