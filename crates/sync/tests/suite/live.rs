use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_store::catalog::{Entry, State};
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_store::manifest::Manifest;
use sift_sync::Report;
use sift_sync::source::Source;
use sift_sync::sync;
use sift_testkit::clock::{Ticking, until};
use sift_testkit::gated::Gated;
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::rig::craft;
use crate::support::{plan, run, segments, tag};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST_LIVE: usize = 64;
const LIMIT: Duration = Duration::from_secs(20);

struct Watching {
    inner: Arc<Memory>,
    seen: Mutex<Vec<usize>>,
    denied: Mutex<Option<&'static str>>,
}

fn counts(watching: &Watching) -> Vec<usize> {
    locked(&watching.seen).clone()
}

fn record(watching: &Watching, path: &Path, bytes: &[u8]) {
    let listed = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let Some(number) = listed.strip_prefix("MANIFEST-") else { return };
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return;
    }
    let Ok(manifest) = Manifest::decode(bytes) else { return };
    locked(&watching.seen).push(manifest.segments.len());
}

impl Space for Watching {}

impl Files for Watching {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let named = |name: &&str| path.components().any(|part| part.as_os_str() == *name);
        if locked(&self.denied).take_if(|name| named(name)).is_some() {
            return Err(Failure::Denied(path.to_owned()));
        }
        self.inner.read(path, from, length, deadline)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
        record(self, path, bytes);
        self.inner.write(path, bytes)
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

struct Store {
    pool: Pool,
    collection: Arc<Collection>,
    tree: Arc<Tree>,
    watching: Arc<Watching>,
}

impl Store {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Self::staffed(2)
    }

    fn staffed(threads: usize) -> Result<Self, Box<dyn std::error::Error>> {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
        let inner = Arc::new(Memory::from(Arc::clone(&clock)));
        let watching = Arc::new(Watching { inner, seen: Mutex::new(Vec::new()), denied: Mutex::new(None) });
        let files: Arc<dyn Files> = Arc::<Watching>::clone(&watching);
        let pool = Pool::start(threads, Arc::clone(&clock))?;
        let collection = Arc::new(Collection::open(files, clock, Path::new("store"), Arc::new(Alone))?);
        Ok(Self { pool, collection, tree: Arc::new(Tree::default()), watching })
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let closed = self.pool.close();
        assert!(closed.is_ok(), "{closed:?}");
    }
}

fn fill(tree: &Tree, from: usize, count: usize) {
    for number in (from..).take(count) {
        tree.put(&format!("docs/d{number:03}.txt"), &format!("ferry {} cargo", tag(number)));
    }
}

#[test]
fn a_sync_never_publishes_a_manifest_over_64_segments() -> Tested {
    let store = Store::new()?;
    fill(&store.tree, 0, 400);
    let tree: Arc<Tree> = Arc::clone(&store.tree);
    let source: Arc<dyn Source> = tree;
    let report = sync(&store.pool, &store.collection, source, plan(3, Duration::from_secs(60)))?;
    let seen = counts(&store.watching);
    assert_ne!(seen.len(), 0, "no manifest was published");
    let most = seen.iter().copied().max().unwrap_or(0);
    assert!(most <= MOST_LIVE, "a live manifest held {most} segments: {seen:?}");
    assert_eq!((report.added, report.passages), (400, 400));
    let snapshot = store.collection.snapshot();
    assert_eq!(snapshot.manifest().documents, 400);
    assert!(snapshot.manifest().segments.len() < MOST_LIVE, "the sync ended with too many segments");
    Ok(())
}

#[test]
fn a_search_during_a_sync_never_meets_more_than_64_segments() -> Tested {
    let kit = Kit::new()?;
    fill(&kit.tree, 0, 150);
    let gated = Arc::new(Gated::holding(Arc::clone(&kit.tree), "docs/d070.txt"));
    let source: Arc<dyn Source> = Arc::<Gated>::clone(&gated);
    let report = std::thread::scope(|scope| -> Result<Report, Failure> {
        let running = scope.spawn(|| sync(&kit.pool, &kit.collection, source, plan(1, Duration::from_millis(100))));
        let deadline = Deadline::within(kit.clock.as_ref(), LIMIT);
        until(|| !kit.collection.snapshot().parts().is_empty() || deadline.passed(kit.clock.as_ref()));
        let snapshot = kit.collection.snapshot();
        let live = snapshot.manifest().segments.len();
        let answer = kit
            .search("ferry", 100_000)
            .map_err(|refusal| Failure::Refused { path: PathBuf::from("store"), reason: refusal.to_string() });
        gated.open();
        let report = running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        assert!(live <= MOST_LIVE, "a search during the sync met {live} segments");
        let found = answer?.hits.len();
        assert!(found > 0 && found < 150, "the search found {found} documents during the sync");
        Ok(report)
    })?;
    assert_eq!((report.added, report.passages), (150, 150));
    assert_eq!(kit.collection.snapshot().manifest().documents, 150);
    Ok(())
}

fn assert_sealed(documents: usize, sealed: usize) -> Tested {
    let store = Store::staffed(1)?;
    fill(&store.tree, 0, documents);
    let source: Arc<dyn Source> = Arc::<Tree>::clone(&store.tree);
    let report = sync(&store.pool, &store.collection, source, plan(3, Duration::from_secs(60)))?;
    assert_eq!((counts(&store.watching).first().copied(), report.added), (Some(sealed), wide(documents)));
    Ok(())
}

#[test]
fn a_store_seals_its_first_32_segments_at_the_planned_size() -> Tested {
    assert_sealed(96, 32)
}

#[test]
fn a_sync_whose_texts_change_places_never_publishes_a_manifest_over_64_segments() -> Tested {
    let store = Store::new()?;
    fill(&store.tree, 0, 400);
    let source = || -> Arc<dyn Source> { Arc::<Tree>::clone(&store.tree) };
    sync(&store.pool, &store.collection, source(), plan(3, Duration::from_secs(60)))?;
    locked(&store.watching.seen).clear();
    for number in 0..400 {
        store.tree.put(&format!("docs/d{number:03}.txt"), &format!("ferry {} cargo", tag(399 - number)));
        store.tree.put(&format!("docs/d{number:03}n.txt"), &format!("granite {} slate", tag(number)));
    }
    let report = sync(&store.pool, &store.collection, source(), plan(3, Duration::ZERO))?;
    assert_eq!((report.added, report.changed, report.failures), (400, 400, 0));
    let seen = counts(&store.watching);
    let most = seen.iter().copied().max().unwrap_or(0);
    assert!((9..=MOST_LIVE).contains(&most), "a live manifest held {most} segments: {seen:?}");
    let snapshot = store.collection.snapshot();
    let live = snapshot.parts().iter().map(|part| part.opened.rows.count().saturating_sub(part.dead.count()));
    assert_eq!((snapshot.manifest().documents, live.sum::<u32>()), (800, 800));
    Ok(())
}

#[test]
fn a_crowded_store_seals_segments_a_tier_larger_from_32() -> Tested {
    assert_sealed(120, 33)
}

#[test]
fn a_crowded_store_seals_sixteen_segments_a_tier_larger_until_it_holds_48() -> Tested {
    assert_sealed(480, 48)
}

#[test]
fn a_crowded_store_seals_what_is_short_of_two_tiers_from_48_only_at_the_end() -> Tested {
    assert_sealed(528, 49)
}

#[test]
fn a_crowded_store_seals_segments_two_tiers_larger_from_48() -> Tested {
    assert_sealed(672, 49)
}

#[test]
fn a_crowded_store_seals_what_is_left_past_a_segment_two_tiers_larger_at_the_end() -> Tested {
    assert_sealed(675, 50)
}

#[test]
fn a_sync_stopped_by_a_read_it_cannot_make_removes_nothing() -> Tested {
    let store = Store::new()?;
    fill(&store.tree, 0, 2);
    let source = || -> Arc<dyn Source> { Arc::<Tree>::clone(&store.tree) };
    let every = Duration::from_secs(60);
    assert_eq!(sync(&store.pool, &store.collection, source(), plan(3, every))?.added, 2);
    fill(&store.tree, 2, 1);
    let files: Arc<dyn Files> = Arc::<Watching>::clone(&store.watching);
    let uncached =
        Arc::new(Collection::open(files, Arc::new(SystemClock::default()), Path::new("store"), Arc::new(Alone))?);
    *locked(&store.watching.denied) = Some("catalog");
    let stopped = sync(&store.pool, &uncached, source(), plan(3, every));
    assert!(matches!(stopped, Err(Failure::Denied(_))), "{stopped:?}");
    assert_eq!((*locked(&store.watching.denied), uncached.snapshot().manifest().documents), (None, 2));
    let kept = uncached.snapshot().catalog().get(uncached.working(), "docs/d000.txt")?;
    assert!(matches!(kept, Some(Entry { state: State::Entered { .. }, .. })), "{kept:?}");
    let after = sync(&store.pool, &uncached, source(), plan(3, every))?;
    assert_eq!((after.added, after.removed, after.unchanged), (1, 0, 2));
    Ok(())
}

#[test]
fn a_sync_is_not_cut_by_a_clock_that_runs_past_any_moment_between_two_reads() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    fill(&kit.tree, 0, 9);
    assert_eq!(kit.sync()?.added, 9);
    ticking.tick(Duration::from_secs(61));
    fill(&kit.tree, 9, 9);
    kit.tree.put("docs/d000.txt", "ferry changed cargo");
    let report = kit.sync();
    ticking.tick(Duration::ZERO);
    let report = report?;
    assert_eq!((report.added, report.changed, report.unchanged), (9, 1, 8));
    Ok(())
}

fn left_of(count: usize) -> Result<usize, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for number in 0..count {
        craft(&kit.collection, &[tag(number)])?;
    }
    let turn = kit.collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    for (number, segment) in manifest.segments.iter_mut().enumerate() {
        segment.rules = wide(number.max(1));
    }
    turn.publish(manifest)?;
    run(&kit, plan(16, Duration::from_millis(1)))?;
    Ok(segments(&kit))
}

#[test]
fn a_store_of_more_than_64_segments_merges_the_only_two_alike_and_one_of_64_waits_for_more_of_them() -> Tested {
    assert_eq!([left_of(MOST_LIVE)?, left_of(MOST_LIVE + 1)?], [MOST_LIVE, MOST_LIVE]);
    Ok(())
}
