use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::ThreadId;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::time::{Clock, Deadline};
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_store::manifest::{Attached, Manifest, Segment};
use sift_sync::{Heard, Plan, Report, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::at_hand;
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::spaced::Spaced;
use sift_testkit::tree::Tree;

use crate::support::plan;

pub(crate) const EVERY: Duration = Duration::from_millis(1);
const LIMIT: Duration = Duration::from_secs(4);
const THREADS: usize = 4;

#[derive(Default)]
pub(crate) struct Named {
    pub(crate) faults: Vec<String>,
    pub(crate) most: usize,
}

pub(crate) struct Published {
    inner: Arc<Memory>,
    files: &'static str,
    collection: OnceLock<Weak<Collection>>,
    pub(crate) named: Mutex<Named>,
    syncing: ThreadId,
    pub(crate) stalled: AtomicBool,
    pub(crate) begun: AtomicU64,
    pub(crate) overdue: AtomicU64,
}

fn held(published: &Published) -> Vec<Segment> {
    let collection = published.collection.get().and_then(Weak::upgrade);
    collection.map_or_default(|collection| collection.snapshot().manifest().segments.clone())
}

pub(crate) fn wait(published: &Published, holds: impl Fn() -> bool) {
    let clock = SystemClock::default();
    let deadline = Deadline::within(&clock, LIMIT);
    until(|| holds() || deadline.passed(&clock));
    published.overdue.fetch_add(u64::from(!holds()), Ordering::SeqCst);
}

fn reach(segment: &Segment) -> u32 {
    segment.parts.last().map_or(0, end)
}

const fn end(file: &Attached) -> u32 {
    file.first.saturating_add(file.rows)
}

fn faults_of(segment: &Segment, before: Option<&Segment>) -> Vec<String> {
    let starts = segment.parts.iter().map(|file| file.first);
    let ends = std::iter::once(0).chain(segment.parts.iter().map(end));
    let mut faults = Vec::new();
    if starts.zip(ends).any(|(first, reached)| first != reached) || reach(segment) > segment.rows {
        faults.push(format!("the files of segment {} do not follow each other: {:?}", segment.id, segment.parts));
    }
    if let Some(before) = before {
        let named = reach(before);
        let fresh = segment.parts.iter().filter(|file| before.parts.iter().all(|held| held.id != file.id));
        let beyond = fresh.filter(|file| file.first < named && end(file) > named);
        faults.extend(beyond.map(|file| format!("file {} holds rows from below and beyond row {named}", file.id)));
    }
    faults
}

fn note(named: &mut Named, held: &[Segment], manifest: &Manifest) {
    let files: Vec<u64> =
        manifest.segments.iter().flat_map(|segment| segment.parts.iter().map(|file| file.id)).collect();
    if files.iter().collect::<BTreeSet<&u64>>().len() != files.len() {
        named.faults.push(format!("manifest {} names a vector file twice", manifest.number));
    }
    let before = |id: u64| held.iter().find(|segment| segment.id == id);
    let faults: Vec<String> =
        manifest.segments.iter().flat_map(|segment| faults_of(segment, before(segment.id))).collect();
    named.faults.extend(faults);
    named.most = manifest.segments.iter().map(|segment| segment.parts.len()).fold(named.most, usize::max);
}

impl Space for Published {
    fn free(&self, folder: &Path) -> Result<u64, Failure> {
        Spaced { inner: Arc::clone(&self.inner) }.free(folder)
    }
}

impl Files for Published {
    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        let joining = path.to_string_lossy().contains(self.files) && std::thread::current().id() != self.syncing;
        if joining {
            self.begun.fetch_add(1, Ordering::SeqCst);
            wait(self, || !self.stalled.load(Ordering::SeqCst));
        }
        self.inner.create(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        let bytes = self.inner.read(from, 0, self.inner.length(from)?, Deadline::never())?;
        match Manifest::decode(&bytes) {
            Ok(manifest) => note(&mut locked(&self.named), &held(self), &manifest),
            Err(damaged) => locked(&self.named).faults.push(format!("{}: {damaged:?}", from.display())),
        }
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

pub(crate) struct Observed {
    pub(crate) kit: Kit,
    pub(crate) published: Arc<Published>,
}

impl Observed {
    pub(crate) fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Self::watching(".vec-")
    }

    pub(crate) fn watching(stalling: &'static str) -> Result<Self, Box<dyn std::error::Error>> {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
        let files = Arc::new(Memory::from(Arc::clone(&clock)));
        let published = Arc::new(Published {
            inner: Arc::clone(&files),
            files: stalling,
            collection: OnceLock::new(),
            named: Mutex::default(),
            syncing: std::thread::current().id(),
            stalled: AtomicBool::new(false),
            begun: AtomicU64::default(),
            overdue: AtomicU64::default(),
        });
        let storage: Arc<dyn Files> = Arc::<Published>::clone(&published);
        let collection = Arc::new(Collection::open(storage, Arc::clone(&clock), Path::new("store"), Arc::new(Alone))?);
        published.collection.set(Arc::downgrade(&collection)).map_err(|_twice| "the collection was set twice")?;
        let pool = Pool::start(THREADS, Arc::clone(&clock))?;
        Ok(Self {
            kit: Kit { files, tree: Arc::new(Tree::default()), clock, pool, collection, converter: None },
            published,
        })
    }

    pub(crate) fn synced(
        &self,
        rows: usize,
        encoder: Arc<dyn Encoder>,
        hear: &(dyn Fn(Heard) + Sync),
    ) -> Result<Report, Failure> {
        let kit = &self.kit;
        let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(rows, EVERY) };
        watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, hear)
    }
}
