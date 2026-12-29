use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_core::wire::Damaged;
use sift_store::cache::Cache;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Io, Space};
use sift_store::manifest::{FORMAT, Manifest};
use sift_store::publish::{Linked, newest, place, publish, resumed, sweep};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::memory::{Memory, refuse_a_removal};

const CHECKSUM: usize = 8;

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

#[test]
fn a_store_that_lost_its_manifest_is_known_by_what_lies_in_any_folder_of_its_data_and_begins_after_it() -> Tested {
    for (name, next) in [("seg/7.text", 8), ("catalog/3", 4), ("pages/12", 13), ("held/5", 6)] {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
        let (files, cache, folder) = (Memory::from(clock), Cache::new(0), Path::new("store"));
        place(&files, folder, name, b"left")?;
        let found = resumed(Io { files: &files, cache: &cache, deadline }, folder)?;
        assert_eq!((found.manifest.lacking, found.manifest.next), (true, next), "{name}");
    }
    Ok(())
}

#[test]
fn a_manifest_that_says_neither_yes_nor_no_about_what_it_lacks_is_damaged() -> Tested {
    let written = Manifest { number: 5, format: FORMAT, ..Manifest::default() }.encode();
    let mut body = written.get(..written.len().saturating_sub(CHECKSUM)).ok_or("a body")?.to_vec();
    assert_eq!(body.pop(), Some(0));
    body.push(2);
    let sum = sift_core::hash::checksum(&body).to_le_bytes();
    body.extend_from_slice(&sum);
    assert_eq!(Manifest::decode(&body), Err(Damaged));
    Ok(())
}

#[test]
fn a_file_that_goes_by_itself_while_a_store_is_swept_is_taken_for_swept() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let (files, folder) = (Memory::from(clock), Path::new("store"));
    for name in ["seg/7.text", "seg/8.text"] {
        place(&files, folder, name, b"orphan")?;
    }
    refuse_a_removal(&files.faults, "7.text", Failure::Missing(folder.join("seg/7.text")));
    sweep(&files, folder, &BTreeSet::new(), &["seg"])?;
    assert_eq!(files.faults.paths(), [folder.join("seg/7.text")]);
    Ok(())
}

#[test]
fn while_an_older_manifest_cannot_be_removed_a_sweep_leaves_the_files_it_may_name_to_the_next_one() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let (files, folder) = (Memory::from(clock), Path::new("store"));
    let left = ["MANIFEST-1", "MANIFEST-2", "seg/1.lex"].map(|name| folder.join(name));
    for path in &left {
        files.write(path, b"left")?;
    }
    let (older, named) = (folder.join("MANIFEST-1"), BTreeSet::from(["MANIFEST-2".to_owned()]));
    refuse_a_removal(&files.faults, "MANIFEST-1", Failure::Barred { path: older, tries: 1 });
    sweep(&files, folder, &named, &["", "seg"])?;
    assert_eq!(files.faults.paths(), left);
    sweep(&files, folder, &named, &["", "seg"])?;
    assert_eq!(files.faults.paths(), [folder.join("MANIFEST-2")]);
    Ok(())
}

#[test]
fn a_newest_manifest_that_reads_back_damaged_once_is_not_given_up_for_the_older_one_beside_it() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    let (files, cache, folder) = (Memory::from(clock), Cache::new(0), Path::new("store"));
    for number in [4, 5] {
        publish(&files, folder, &Manifest { number, format: FORMAT, ..Manifest::default() })?.settle()?;
    }
    let (path, looks) = (folder.join("MANIFEST-5"), AtomicU64::new(0));
    files.faults.damage(&path, 3);
    let mended = |asked: &Path| {
        if asked == path && looks.fetch_add(1, Ordering::SeqCst) == 1 {
            files.faults.damage(&path, 3);
        }
    };
    let owned = Short { inner: &files, cut: Path::new("none"), before: &mended };
    let found = resumed(Io { files: &owned, cache: &cache, deadline }, folder)?;
    assert_eq!((found.manifest.number, found.lost), (5, None));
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
