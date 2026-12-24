use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Io, Space};
use sift_store::manifest::{FORMAT, Manifest};
use sift_store::publish::{Linked, newest, publish, resumed};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Short<'a> {
    inner: &'a Memory,
    cut: &'a Path,
    before: &'a (dyn Fn(&Path) + Sync),
}

impl Space for Short<'_> {}

impl Files for Short<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        (self.before)(path);
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let mut bytes = self.inner.read(path, from, length, deadline)?;
        if path == self.cut {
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
        publish(&files, folder, &Manifest { number, format: FORMAT, ..Manifest::default() })?.settle()?;
    }
    let newest_path = folder.join("MANIFEST-2");
    let short = Short { inner: &files, cut: &newest_path, before: &|_| {} };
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
        publish(&files, folder, &Manifest { number, format: FORMAT, ..Manifest::default() })?.settle()?;
    }
    let deadline = Deadline::within(ticking.as_ref(), Duration::from_secs(60));
    ticking.rest(Duration::from_secs(3600));
    let io = Io { files: &files, cache: &cache, deadline };
    assert!(matches!(newest(io, folder), Err(Failure::Late(_))));
    Ok(())
}

#[test]
fn a_manifest_that_reads_back_damaged_twice_and_then_whole_costs_nothing_and_three_times_is_damaged() -> Tested {
    for (spoiled, whole) in [(1, true), (2, true), (3, false)] {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
        let (files, cache, folder) = (Memory::from(clock), Cache::new(0), Path::new("store"));
        let manifest = Manifest { number: 5, next: 8, format: FORMAT, ..Manifest::default() };
        publish(&files, folder, &manifest)?.settle()?;
        let (path, looks) = (folder.join("MANIFEST-5"), AtomicU64::new(0));
        files.faults.damage(&path, 3);
        let mended = |_: &Path| {
            if looks.fetch_add(1, Ordering::SeqCst) == spoiled {
                files.faults.damage(&path, 3);
            }
        };
        let owned = Short { inner: &files, cut: Path::new("none"), before: &mended };
        let found = resumed(Io { files: &owned, cache: &cache, deadline }, folder)?;
        let (lost, emptied) = (Failure::Damaged(path.clone()), Manifest { next: 0, lacking: true, ..manifest.clone() });
        let expected = if whole { (manifest, None) } else { (emptied, Some(lost)) };
        assert_eq!((found.manifest, found.lost), expected, "damaged for {spoiled} looks");
    }
    Ok(())
}

fn found_while_replaced(times: u64) -> Result<(Result<Manifest, Failure>, u64), Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    let (files, cache, folder) = (Memory::from(clock), Cache::new(0), Path::new("store"));
    let numbered = |number: u64| Manifest { number, format: FORMAT, ..Manifest::default() };
    publish(&files, folder, &numbered(1))?.settle()?;
    let replaced = AtomicU64::new(0);
    let replace = |path: &Path| {
        let number = replaced.load(Ordering::SeqCst).saturating_add(1);
        if number <= times {
            assert_eq!(path, folder.join(format!("MANIFEST-{number}")));
            assert_eq!(
                publish(&files, folder, &numbered(number.saturating_add(1)))
                    .and_then(Linked::settle)
                    .and_then(|()| files.remove(path)),
                Ok(())
            );
            replaced.store(number, Ordering::SeqCst);
        }
    };
    let owned = Short { inner: &files, cut: Path::new("none"), before: &replace };
    let found = newest(Io { files: &owned, cache: &cache, deadline }, folder);
    Ok((found, replaced.load(Ordering::SeqCst)))
}

#[test]
fn a_manifest_its_owner_replaces_while_it_is_looked_for_is_looked_for_again_and_no_more_than_three_times() -> Tested {
    for times in 0..3 {
        let (found, replaced) = found_while_replaced(times)?;
        assert_eq!((found.map(|manifest| manifest.number), replaced), (Ok(times + 1), times));
    }
    let (found, replaced) = found_while_replaced(9)?;
    assert_eq!((found, replaced), (Err(Failure::Missing("store/MANIFEST-3".into())), 3));
    Ok(())
}
