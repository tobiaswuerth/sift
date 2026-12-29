use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Clock;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_store::catalog::Stamp;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::sync;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Cycle {
    listed: AtomicUsize,
}

impl Source for Cycle {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        let count = self.listed.fetch_add(1, Ordering::SeqCst);
        if count >= 1000 {
            return Err(Failure::Refused { path: folder.into(), reason: "too deep".to_owned() });
        }
        Ok(Listing { files: Vec::new(), folders: vec!["a".to_owned()], unnamed: Vec::new() })
    }

    fn read(&self, _path: &str, _from: u64, _most: u64) -> Result<Extract, Failure> {
        Ok(Extract { bytes: Vec::new(), stamp: Stamp { size: 0, changed: 0 } })
    }
}

struct Lagging {
    listings: AtomicUsize,
    reads: AtomicUsize,
}

impl Source for Lagging {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        let changed = if self.listings.fetch_add(1, Ordering::SeqCst) < 2 { 1 } else { 2 };
        let files = vec![sift_sync::source::Listed { name: "change.txt".to_owned(), size: 6, changed }];
        Ok(Listing { files, folders: Vec::new(), unnamed: Vec::new() })
    }

    fn read(&self, _path: &str, _from: u64, _most: u64) -> Result<Extract, Failure> {
        let bytes = if self.reads.fetch_add(1, Ordering::SeqCst) == 0 { b"before" } else { b"after!" };
        Ok(Extract { bytes: bytes.to_vec(), stamp: Stamp { size: 6, changed: 2 } })
    }
}

#[test]
fn a_file_read_under_another_stamp_than_its_listing_gave_is_read_twice_and_left_alone_once_it_holds_still() -> Tested {
    let kit = sift_testkit::kit::Kit::new()?;
    let source = Arc::new(Lagging { listings: AtomicUsize::new(0), reads: AtomicUsize::new(0) });
    let mut reads = Vec::new();
    for _ in 0..4 {
        let shared: Arc<dyn Source> = Arc::<Lagging>::clone(&source);
        sync(&kit.pool, &kit.collection, shared, plan(3, Duration::from_secs(60)))?;
        reads.push(source.reads.load(Ordering::SeqCst));
    }
    assert_eq!(reads, [2, 4, 4, 4]);
    assert_eq!((kit.found("before")?.len(), kit.found("after")?.len()), (0, 1));
    assert_eq!(kit.collection.snapshot().manifest().documents, 1);
    Ok(())
}

#[test]
fn a_sync_killed_and_resumed_in_a_loop_still_completes() -> Tested {
    let mut kit = sift_testkit::kit::Kit::new()?;
    for number in 0..24 {
        kit.tree.put(&format!("docs/d{number:03}.txt"), &format!("ferry cargo {number}"));
    }
    let seed = Arc::new(kit.files.faults.restarted());
    kit.collection = crate::support::reopened(&seed, &kit.clock)?;
    kit.sync()?;
    for round in 0..8_u64 {
        let files = Arc::new(kit.files.faults.restarted());
        kit.collection = crate::support::reopened(&files, &kit.clock)?;
        let begin = files.faults.changes();
        files.faults.crash_at(begin.saturating_add(round % 5).saturating_add(1));
        let _ended = kit.sync();
    }
    let after = Arc::new(kit.files.faults.restarted());
    kit.collection = crate::support::reopened(&after, &kit.clock)?;
    let report = kit.sync()?;
    assert_eq!((report.failures, kit.collection.snapshot().manifest().documents), (0, 24));
    assert_eq!(kit.found("ferry")?.len(), 24);
    let leftovers = after.faults.paths().into_iter().filter(|path| path.to_string_lossy().contains("tmp")).count();
    assert_eq!(leftovers, 0);
    Ok(())
}

#[test]
fn a_folder_that_contains_itself_is_bounded() -> Tested {
    let kit = sift_testkit::kit::Kit::new()?;
    let source = Arc::new(Cycle { listed: AtomicUsize::new(0) });
    let owned = Arc::clone(&source);
    let shared: Arc<dyn Source> = owned;
    let report = sync(&kit.pool, &kit.collection, shared, plan(3, Duration::from_secs(60)))?;
    let calls = source.listed.load(Ordering::SeqCst);
    assert_eq!(report.failures, 1);
    assert!(calls <= 300, "listed {calls} folders");
    let reason = report.failed.first().map_or("", |skipped| skipped.reason.as_str());
    assert!(reason.contains("nested deeper"), "{reason}");
    Ok(())
}

struct Echoing {
    tree: Arc<Tree>,
    times: usize,
    listed: AtomicUsize,
}

impl Source for Echoing {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        if folder == "docs" {
            self.listed.fetch_add(1, Ordering::SeqCst);
        }
        let mut listing = self.tree.list(folder)?;
        if folder.is_empty() {
            listing.folders = vec!["docs".to_owned(); self.times];
        }
        Ok(listing)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        self.tree.read(path, from, most)
    }
}

fn listings_of_a_folder_named(times: usize) -> Result<[u64; 3], Box<dyn std::error::Error>> {
    let kit = sift_testkit::kit::Kit::new()?;
    kit.tree.put("docs/one.txt", "granite note");
    let source = Arc::new(Echoing { tree: Arc::clone(&kit.tree), times, listed: AtomicUsize::new(0) });
    let owned = Arc::clone(&source);
    let shared: Arc<dyn Source> = owned;
    let report = sync(&kit.pool, &kit.collection, shared, plan(3, Duration::from_secs(60)))?;
    Ok([report.added, report.failures, u64::try_from(source.listed.load(Ordering::SeqCst))?])
}

#[test]
fn a_folder_listed_twice_is_listed_once() -> Tested {
    assert_eq!(listings_of_a_folder_named(2)?, [1, 0, 1]);
    Ok(())
}

#[test]
fn a_folder_that_its_parent_names_five_times_is_listed_once() -> Tested {
    assert_eq!(listings_of_a_folder_named(5)?, [1, 0, 1]);
    Ok(())
}

#[test]
fn a_three_hundred_character_name_is_indexed() -> Tested {
    let kit = sift_testkit::kit::Kit::new()?;
    let name = format!("{}.txt", "n".repeat(300));
    kit.tree.put(&name, "granite note");
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(kit.found("granite")?.len(), 1);
    Ok(())
}

#[test]
fn a_record_with_a_megabyte_id_is_indexed_once() -> Tested {
    let kit = sift_testkit::kit::Kit::new()?;
    let id = "i".repeat(1 << 20);
    let line = format!("{{\"id\": \"{id}\", \"text\": \"granite note\"}}\n");
    kit.tree.put("big.jsonl", &line);
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(kit.collection.snapshot().manifest().documents, 1);
    let files = Arc::new(kit.files.faults.restarted());
    let again = kit.again(&files)?;
    let path = format!("big.jsonl#{id}");
    let entry = again.collection.snapshot().catalog().get(again.collection.working(), &path)?;
    assert_eq!(entry.map(|entry| entry.path), Some(path));
    Ok(())
}

#[test]
fn a_record_id_that_names_a_file_does_not_hide_either() -> Tested {
    let kit = sift_testkit::kit::Kit::new()?;
    kit.tree.put("notes.jsonl", "{\"id\": \"other.txt\", \"text\": \"alpha record\"}\n");
    kit.tree.put("notes.jsonl#other.txt", "beta file");
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (1, 1));
    assert_eq!(report.failed.first().map(|skipped| skipped.path.as_str()), Some("notes.jsonl"));
    assert!(report.failed.first().is_some_and(|skipped| skipped.reason.contains("another document")));
    assert_eq!(kit.found("beta")?.len(), 1);
    assert_eq!(kit.found("alpha")?.len(), 0);
    Ok(())
}

#[test]
fn a_file_that_later_lands_on_a_record_address_does_not_hide_the_record() -> Tested {
    let kit = sift_testkit::kit::Kit::new()?;
    kit.tree.put("notes.jsonl", "{\"id\": \"other.txt\", \"text\": \"alpha record\"}\n");
    assert_eq!(kit.sync()?.added, 1);
    kit.tree.put("notes.jsonl#other.txt", "beta file");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.failures), (0, 0, 1));
    assert!(report.failed.first().is_some_and(|skipped| skipped.reason.contains("another document")));
    assert_eq!(kit.found("alpha")?.len(), 1);
    assert_eq!(kit.found("beta")?.len(), 0);
    Ok(())
}

#[test]
fn a_record_that_replaces_a_vanished_file_address_is_refused() -> Tested {
    let kit = sift_testkit::kit::Kit::new()?;
    kit.tree.put("notes.jsonl#other.txt", "beta file");
    assert_eq!(kit.sync()?.added, 1);
    kit.tree.remove("notes.jsonl#other.txt");
    kit.tree.put("notes.jsonl", "{\"id\": \"other.txt\", \"text\": \"alpha record\"}\n");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.failures), (0, 0, 1, 1));
    assert_eq!(report.failed.first().map(|skipped| skipped.path.as_str()), Some("notes.jsonl"));
    assert!(report.failed.first().is_some_and(|skipped| skipped.reason.contains("another document")));
    assert_eq!(kit.found("beta")?.len(), 0);
    assert_eq!(kit.found("alpha")?.len(), 0);
    Ok(())
}

#[test]
fn a_file_in_a_later_folder_that_lands_on_a_record_address_is_named() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let memory = Arc::new(Memory::from(Arc::clone(&clock)));
    let pool = Pool::start(1, Arc::clone(&clock))?;
    let held: Arc<dyn Files> = Arc::<Memory>::clone(&memory);
    let collection = Arc::new(Collection::open(held, Arc::clone(&clock), Path::new("store"), Arc::new(Alone))?);
    let tree = Arc::new(Tree::default());
    tree.put("root.jsonl", "{\"id\": \"sub/file.txt\", \"text\": \"alpha record\"}\n");
    tree.put("root.jsonl#sub/file.txt", "beta file");
    let owned = Arc::clone(&tree);
    let source: Arc<dyn Source> = owned;
    let report = sync(&pool, &collection, source, plan(3, Duration::from_secs(60)))?;
    assert_eq!((report.added, report.failures), (1, 1));
    assert_eq!(report.failed.first().map(|skipped| skipped.path.as_str()), Some("root.jsonl#sub/file.txt"));
    assert!(report.failed.first().is_some_and(|skipped| skipped.reason.contains("another document")));
    let check = sift_testkit::kit::Kit::over(memory, tree, clock)?;
    assert_eq!(check.found("alpha")?.len(), 1);
    assert_eq!(check.found("beta")?.len(), 0);
    pool.close()?;
    Ok(())
}

#[test]
fn a_record_that_later_lands_on_a_file_address_does_not_hide_the_file() -> Tested {
    let kit = sift_testkit::kit::Kit::new()?;
    kit.tree.put("notes.jsonl#other.txt", "beta file");
    assert_eq!(kit.sync()?.added, 1);
    kit.tree.put("notes.jsonl", "{\"id\": \"other.txt\", \"text\": \"alpha record\"}\n");
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.failures), (0, 0, 1));
    assert_eq!(report.failed.first().map(|skipped| skipped.path.as_str()), Some("notes.jsonl"));
    assert!(report.failed.first().is_some_and(|skipped| skipped.reason.contains("another document")));
    assert_eq!(kit.found("beta")?.len(), 1);
    assert_eq!(kit.found("alpha")?.len(), 0);
    Ok(())
}

struct Both {
    inner: Arc<Memory>,
    gate: Arc<Barrier>,
    open: AtomicUsize,
}

impl Space for Both {}

impl Files for Both {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        if path.to_string_lossy().contains(".text") && self.open.fetch_add(1, Ordering::SeqCst) < 2 {
            self.gate.wait();
        }
        self.inner.create(path)
    }

    fn read(
        &self,
        path: &Path,
        from: u64,
        length: u64,
        deadline: sift_core::time::Deadline,
    ) -> Result<Vec<u8>, Failure> {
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

struct Overlap {
    tree: Arc<Tree>,
    gate: Arc<Barrier>,
}

impl Source for Overlap {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let bytes = self.tree.read(path, from, most)?;
        self.gate.wait();
        Ok(bytes)
    }
}

#[test]
fn two_syncs_of_one_collection_at_once_keep_one_copy() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let memory = Arc::new(Memory::from(Arc::clone(&clock)));
    let gate = Arc::new(Barrier::new(2));
    let files = Arc::new(Both { inner: Arc::clone(&memory), gate: Arc::clone(&gate), open: AtomicUsize::new(0) });
    let pool = Pool::start(4, Arc::clone(&clock))?;
    let held: Arc<dyn Files> = Arc::<Both>::clone(&files);
    let collection = Arc::new(Collection::open(held, Arc::clone(&clock), Path::new("store"), Arc::new(Alone))?);
    let tree = Arc::new(Tree::default());
    tree.put("docs/one.txt", "granite note");
    let make = || Arc::new(Overlap { tree: Arc::clone(&tree), gate: Arc::clone(&gate) });
    let (one, two) = std::thread::scope(|scope| {
        let one = scope.spawn(|| sync(&pool, &collection, make(), plan(3, Duration::from_secs(60))));
        let two = scope.spawn(|| sync(&pool, &collection, make(), plan(3, Duration::from_secs(60))));
        (one.join(), two.join())
    });
    one.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
    two.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
    let snapshot = collection.snapshot();
    assert_eq!((snapshot.parts().len(), snapshot.manifest().documents), (1, 1));
    let found =
        sift_testkit::kit::Kit::over(Arc::clone(&memory), Arc::clone(&tree), Arc::clone(&clock))?.found("granite")?;
    assert_eq!(found.len(), 1);
    pool.close()?;
    Ok(())
}
