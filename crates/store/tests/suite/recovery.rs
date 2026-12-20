use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Io, Space};
use sift_store::manifest::{FORMAT, Manifest};
use sift_store::publish::{newest, publish};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Short<'a> {
    inner: &'a Memory,
    short: &'a Path,
}

impl Space for Short<'_> {}

impl Files for Short<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let mut bytes = self.inner.read(path, from, length, deadline)?;
        if path == self.short {
            bytes.truncate(bytes.len().saturating_sub(1));
        }
        Ok(bytes)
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
fn a_manifest_whose_read_falls_short_is_passed_over_for_an_older_whole_one() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    let files = Memory::from(clock);
    let cache = Cache::new(0);
    let folder = Path::new("store");
    for number in 1..=2 {
        publish(&files, folder, &Manifest { number, format: FORMAT, ..Manifest::default() })?;
    }
    let newest_path = folder.join("MANIFEST-2");
    let short = Short { inner: &files, short: &newest_path };
    let io = Io { files: &short, cache: &cache, deadline };
    assert_eq!(newest(io, folder)?, Manifest { number: 1, format: FORMAT, ..Manifest::default() });
    Ok(())
}

#[test]
fn a_manifest_that_runs_late_is_refused_instead_of_passed_over() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let clock: Arc<dyn Clock> = Arc::<Ticking>::clone(&ticking);
    let files = Memory::from(clock);
    let cache = Cache::new(0);
    let folder = Path::new("store");
    for number in 1..=2 {
        publish(&files, folder, &Manifest { number, format: FORMAT, ..Manifest::default() })?;
    }
    let deadline = Deadline::within(ticking.as_ref(), Duration::from_secs(60));
    ticking.rest(Duration::from_secs(3600));
    let io = Io { files: &files, cache: &cache, deadline };
    assert!(matches!(newest(io, folder), Err(Failure::Late(_))));
    Ok(())
}
