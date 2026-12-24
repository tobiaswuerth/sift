use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_core::time::{Clock, Deadline};
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_index::segment::{Derived, built};
use sift_index::vectors::{Extent, coded};
use sift_sched::pool::Pool;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_store::manifest::{Attached, vector_name};
use sift_sync::convert::drafted;
use sift_sync::{Plan, Report, sync};
use sift_testkit::encoder::at_hand;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::support::plan;

const EVERY: Duration = Duration::from_millis(20);

pub(crate) type Hook = Box<dyn FnOnce() -> Result<(), Failure> + Send>;

struct Armed {
    pattern: String,
    skip: usize,
    hook: Hook,
}

pub(crate) struct Hooked {
    pub(crate) inner: Arc<Memory>,
    pub(crate) free: AtomicU64,
    armed: Mutex<Option<Armed>>,
}

impl Hooked {
    pub(crate) fn arm(&self, pattern: &str, skip: usize, hook: Hook) {
        *locked(&self.armed) = Some(Armed { pattern: pattern.to_owned(), skip, hook });
    }
}

fn touched(hooked: &Hooked, path: &Path) -> Result<(), Failure> {
    let name = path.to_string_lossy().into_owned();
    let mut armed = locked(&hooked.armed);
    let Some(waiting) = armed.as_mut() else { return Ok(()) };
    if !name.contains(&waiting.pattern) {
        return Ok(());
    }
    if waiting.skip > 0 {
        waiting.skip = waiting.skip.saturating_sub(1);
        return Ok(());
    }
    let fired = armed.take();
    drop(armed);
    fired.map_or(Ok(()), |fired| (fired.hook)())
}

pub(crate) const ROOM: &str = "free space";

impl Space for Hooked {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        touched(self, Path::new(ROOM))?;
        Ok(self.free.load(Ordering::SeqCst))
    }
}

impl Files for Hooked {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        touched(self, path)?;
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        touched(self, to)?;
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        touched(self, to)?;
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

pub(crate) struct Rig {
    pub(crate) pool: Pool,
    pub(crate) collection: Arc<Collection>,
    pub(crate) tree: Arc<Tree>,
    pub(crate) files: Arc<Hooked>,
}

impl Rig {
    pub(crate) fn new() -> Result<Arc<Self>, Box<dyn std::error::Error>> {
        Self::staffed(2)
    }

    pub(crate) fn staffed(threads: usize) -> Result<Arc<Self>, Box<dyn std::error::Error>> {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
        let inner = Arc::new(Memory::from(Arc::clone(&clock)));
        let files = Arc::new(Hooked { inner, free: AtomicU64::new(u64::MAX), armed: Mutex::new(None) });
        let pool = Pool::start(threads, Arc::clone(&clock))?;
        let collection =
            Arc::new(Collection::open(Arc::<Hooked>::clone(&files), clock, Path::new("store"), Arc::new(Alone))?);
        Ok(Arc::new(Self { pool, collection, tree: Arc::new(Tree::default()), files }))
    }

    pub(crate) fn sync(&self, rows: usize) -> Result<Report, Failure> {
        let asked = plan(rows, Duration::from_secs(60));
        sync(&self.pool, &self.collection, Arc::<Tree>::clone(&self.tree), asked)
    }

    pub(crate) fn encoded(&self, encoder: &Arc<dyn Encoder>) -> Result<Report, Failure> {
        encoded(&self.pool, &self.collection, encoder)
    }

    pub(crate) fn craft(&self, texts: &[String]) -> Result<u64, Failure> {
        craft(&self.collection, texts)
    }

    pub(crate) fn attach(&self, segment: u64, first: u32, rows: u32) -> Result<(), Failure> {
        attach(&self.collection, segment, Extent { first, rows, width: WIDTH })
    }

    pub(crate) fn attach_span(&self, segment: u64, first: u32, rows: u32, width: u32) -> Result<(), Failure> {
        attach(&self.collection, segment, Extent { first, rows, width })
    }
}

pub(crate) fn encoded(
    pool: &Pool,
    collection: &Arc<Collection>,
    encoder: &Arc<dyn Encoder>,
) -> Result<Report, Failure> {
    let asked = Plan { encoder: Some(at_hand(Arc::clone(encoder))), ..plan(3, EVERY) };
    sync(pool, collection, Arc::new(Tree::default()), asked)
}

pub(crate) fn craft(collection: &Arc<Collection>, texts: &[String]) -> Result<u64, Failure> {
    let drafts = texts
        .iter()
        .map(|text| drafted(ContentHash::of(text.as_bytes()), plain(text), &Vec::<FieldValue>::new(), Policy::STANDARD))
        .collect();
    sealed(collection, drafts)
}

pub(crate) fn sealed(collection: &Arc<Collection>, drafts: Vec<Derived>) -> Result<u64, Failure> {
    let segment = built(collection, collection.fresh(), drafts)?;
    let id = segment.id;
    let turn = collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    manifest.segments.push(segment);
    turn.publish(manifest)?;
    Ok(id)
}

pub(crate) fn placed(collection: &Collection, segment: u64, extent: Extent) -> Result<Attached, Failure> {
    let Extent { first, rows, width } = extent;
    let id = collection.fresh();
    let count = usize::try_from(rows).unwrap_or(0);
    let codes = vec![0; usize::try_from(width).unwrap_or(0).saturating_mul(count)];
    let file = coded(extent, &codes);
    let imprint = collection.files().place(&vector_name(segment, id), &file)?;
    Ok(Attached { id, first, rows, imprint })
}

pub(crate) fn attach(collection: &Collection, segment: u64, extent: Extent) -> Result<(), Failure> {
    let attached = placed(collection, segment, extent)?;
    let turn = collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    for held in manifest.segments.iter_mut().filter(|held| held.id == segment) {
        held.parts.push(attached);
    }
    turn.publish(manifest).map(drop)
}

impl Drop for Rig {
    fn drop(&mut self) {
        let closed = self.pool.close();
        assert!(closed.is_ok(), "{closed:?}");
    }
}

pub(crate) const WIDTH: u32 = 8;
