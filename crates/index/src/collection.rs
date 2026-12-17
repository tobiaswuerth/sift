use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::catalog::Entry;
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::Manifest;
use sift_store::publish::{newest, placed, publish, swept};

use crate::snapshot::Snapshot;

const CACHE: u64 = 512 << 20;
const PATIENCE: Duration = Duration::from_secs(60);

pub struct Collection {
    files: Arc<dyn Files>,
    clock: Arc<dyn Clock>,
    cache: Cache,
    folder: PathBuf,
    current: Mutex<Arc<Snapshot>>,
    issued: Mutex<Vec<Weak<Snapshot>>>,
    pending: Mutex<HashSet<String>>,
    fresh: AtomicU64,
}

impl Collection {
    pub fn open(files: Arc<dyn Files>, clock: Arc<dyn Clock>, folder: &Path) -> Result<Self, Failure> {
        let cache = Cache::new(CACHE);
        let io = Io { files: files.as_ref(), cache: &cache, deadline: Deadline::within(clock.as_ref(), PATIENCE) };
        let manifest = newest(io, folder)?;
        let named = manifest.names().into_iter().collect();
        swept(files.as_ref(), folder, &named, &["", "seg", "catalog", "tmp"])?;
        let fresh = AtomicU64::new(manifest.next);
        let snapshot = Arc::new(Snapshot::open(io, folder, manifest)?);
        let issued = Mutex::new(vec![Arc::downgrade(&snapshot)]);
        let current = Mutex::new(snapshot);
        Ok(Self { files, clock, cache, folder: folder.to_owned(), current, issued, pending: Mutex::default(), fresh })
    }

    #[must_use]
    pub fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }

    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    #[must_use]
    pub fn io(&self, deadline: Deadline) -> Io<'_> {
        Io { files: self.files.as_ref(), cache: &self.cache, deadline }
    }

    #[must_use]
    pub fn patient(&self) -> Io<'_> {
        self.io(Deadline::within(self.clock.as_ref(), PATIENCE))
    }

    #[must_use]
    pub fn snapshot(&self) -> Arc<Snapshot> {
        Arc::clone(&locked(&self.current))
    }

    pub fn fresh(&self) -> u64 {
        self.fresh.fetch_add(1, Ordering::SeqCst)
    }

    pub fn place(&self, name: &str, bytes: &[u8]) -> Result<(), Failure> {
        locked(&self.pending).insert(name.to_owned());
        placed(self.files.as_ref(), &self.folder, name, bytes)
    }

    pub fn publish(&self, mut manifest: Manifest, catalog: Vec<Entry>) -> Result<Arc<Snapshot>, Failure> {
        let before = self.snapshot();
        manifest.number = before.manifest().number + 1;
        manifest.next = self.fresh.load(Ordering::SeqCst);
        let next = Arc::new(before.next(self.patient(), &self.folder, manifest, catalog)?);
        publish(self.files.as_ref(), &self.folder, next.manifest())?;
        *locked(&self.current) = Arc::clone(&next);
        drop(before);
        let mut issued = locked(&self.issued);
        issued.push(Arc::downgrade(&next));
        let alive: Vec<Arc<Snapshot>> = issued.iter().filter_map(Weak::upgrade).collect();
        issued.retain(|snapshot| snapshot.strong_count() > 0);
        let mut pending = locked(&self.pending);
        pending.retain(|name| !next.manifest().names().contains(name));
        let named = alive.iter().flat_map(|snapshot| snapshot.manifest().names());
        let named = named.chain(pending.iter().cloned()).collect();
        swept(self.files.as_ref(), &self.folder, &named, &["", "seg", "catalog"])?;
        Ok(next)
    }
}
