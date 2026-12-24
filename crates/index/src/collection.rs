use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Helpers;
use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::container::{Container, Imprint, Packed};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Io};
use sift_store::manifest::{FORMAT, Manifest, name};
use sift_store::publish::{Resumed, cleared, drafted, place, promote, publish, resumed, sweep};
use sift_store::spool::Spool;

use crate::order::{TurnOrder, TurnTaken};
use crate::snapshot::{Snapshot, recorded};

const CACHE: u64 = 512 << 20;
const READ_PATIENCE: Duration = Duration::from_secs(60);
const BULK: u64 = 64 << 20;
pub const MOST_LOSSES: u32 = 16;

pub fn retried<T>(attempt: impl Fn() -> T, lost: impl Fn(&T) -> bool) -> T {
    let mut made = attempt();
    for _ in 0..MOST_LOSSES {
        if !lost(&made) {
            break;
        }
        made = attempt();
    }
    made
}

pub struct Collection {
    files: Arc<dyn Files>,
    clock: Arc<dyn Clock>,
    pub(crate) helpers: Arc<dyn Helpers>,
    cache: Cache,
    bulk: Cache,
    folder: PathBuf,
    turn: TurnOrder,
    current: Mutex<Arc<Snapshot>>,
    issued: Mutex<Vec<Weak<Snapshot>>>,
    pending: Mutex<HashSet<String>>,
    writers: Arc<()>,
    fresh: AtomicU64,
    losses: AtomicU64,
}

impl Collection {
    pub fn open(
        files: Arc<dyn Files>,
        clock: Arc<dyn Clock>,
        folder: &Path,
        helpers: Arc<dyn Helpers>,
    ) -> Result<Self, Failure> {
        let cache = Cache::new(CACHE);
        let io = Io { files: files.as_ref(), cache: &cache, deadline: Deadline::within(clock.as_ref(), READ_PATIENCE) };
        let resumed = current(folder, resumed(io, folder)?)?;
        let named = resumed.manifest.names().into_iter().collect();
        sweep(files.as_ref(), folder, &named, &["tmp"])?;
        sweep(files.as_ref(), folder, &named, swept(&resumed.manifest))?;
        let fresh = AtomicU64::new(resumed.manifest.next);
        let snapshot = Arc::new(Snapshot::open(io, folder, resumed)?);
        let issued = Mutex::new(vec![Arc::downgrade(&snapshot)]);
        let current = Mutex::new(snapshot);
        let (bulk, folder, turn) = (Cache::reading_ahead(BULK), folder.to_owned(), TurnOrder::default());
        let (pending, writers, losses) = (Mutex::default(), Arc::default(), AtomicU64::new(0));
        Ok(Self { files, clock, helpers, cache, bulk, folder, turn, current, issued, pending, writers, fresh, losses })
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
    pub fn working(&self) -> Io<'_> {
        self.io(Deadline::never())
    }

    #[must_use]
    pub fn bulk(&self) -> Io<'_> {
        Io { files: self.files.as_ref(), cache: &self.bulk, deadline: Deadline::never() }
    }

    #[must_use]
    pub fn snapshot(&self) -> Arc<Snapshot> {
        Arc::clone(&locked(&self.current))
    }

    pub fn fresh(&self) -> u64 {
        self.fresh.fetch_add(1, Ordering::SeqCst)
    }

    #[must_use]
    pub const fn files(&self) -> Filing<'_> {
        Filing { collection: self }
    }

    #[must_use]
    pub fn turn(&self) -> Turn<'_> {
        let taken = self.turn.taken(self.clock());
        Turn { collection: self, _writing: self.files().writing(), _taken: taken }
    }
}

#[must_use]
pub fn forsaken(collection: &Collection, failure: &Failure, deadline: Deadline) -> bool {
    let Some(_taken) = collection.turn.taken_within(collection.clock(), deadline) else { return false };
    let before = collection.snapshot();
    let Some(path) = failure.unusable() else { return false };
    if before.damaged().iter().any(|lost| lost.unusable() == Some(path)) {
        return true;
    }
    let Some(without) = proven(collection, &before, path, deadline) else { return false };
    let next = Arc::new(without);
    locked(&collection.issued).push(Arc::downgrade(&next));
    *locked(&collection.current) = next;
    collection.losses.fetch_add(1, Ordering::SeqCst);
    true
}

fn proven(collection: &Collection, before: &Snapshot, path: &Path, deadline: Deadline) -> Option<Snapshot> {
    let named = recorded(before.manifest(), &collection.folder, path)?;
    let unshared = Cache::new(0);
    let io = Io { files: collection.files.as_ref(), cache: &unshared, deadline };
    let found = Container::sound(io, path, named).err()?;
    before.without(&collection.folder, &found)
}

pub struct Filing<'a> {
    collection: &'a Collection,
}

impl<'a> Filing<'a> {
    pub fn place(&self, name: &str, packed: &Packed) -> Result<Imprint, Failure> {
        let collection = self.collection;
        tracked(collection, name, || place(collection.files.as_ref(), &collection.folder, name, &packed.bytes))
            .map(|()| packed.imprint)
    }

    pub fn draft(&self, name: &str) -> Result<Box<dyn Draft>, Failure> {
        self.collection.files.create(&drafted(&self.collection.folder, name))
    }

    #[must_use]
    pub fn spools<const N: usize>(&self, name: &str, tags: [&str; N]) -> [Spool<'a>; N] {
        let collection = self.collection;
        tags.map(|tag| Spool::new(collection.files.as_ref(), drafted(&collection.folder, &format!("{name}.{tag}"))))
    }

    pub fn scrap(&self, name: &str) -> Result<(), Failure> {
        self.collection.files.remove(&drafted(&self.collection.folder, name))
    }

    pub fn promote(&self, name: &str) -> Result<(), Failure> {
        let collection = self.collection;
        tracked(collection, name, || promote(collection.files.as_ref(), &collection.folder, name))
    }

    pub fn discard(&self, names: &[String]) -> Result<(), Failure> {
        let collection = self.collection;
        let mut pending = locked(&collection.pending);
        for name in names.iter().filter(|name| pending.remove(*name)) {
            cleared(collection.files.as_ref(), &collection.folder.join(name))?;
        }
        Ok(())
    }

    pub fn sweep(&self) -> Result<(), Failure> {
        let collection = self.collection;
        let mut issued = locked(&collection.issued);
        let alive: Vec<Arc<Snapshot>> = issued.iter().filter_map(Weak::upgrade).collect();
        issued.retain(|snapshot| snapshot.strong_count() > 0);
        let pending = locked(&collection.pending);
        let named = alive.iter().flat_map(|snapshot| snapshot.manifest().names());
        let named = named.chain(pending.iter().cloned()).collect();
        let snapshot = collection.snapshot();
        sweep(collection.files.as_ref(), &collection.folder, &named, swept(snapshot.manifest()))
    }

    #[must_use]
    pub fn writing(&self) -> Writing {
        let _pending = locked(&self.collection.pending);
        Writing { _held: Arc::clone(&self.collection.writers) }
    }

    pub fn clear(&self) -> Result<(), Failure> {
        let collection = self.collection;
        let mut pending = locked(&collection.pending);
        if Arc::strong_count(&collection.writers) > 1 {
            return Ok(());
        }
        pending.clear();
        sweep(collection.files.as_ref(), &collection.folder, &BTreeSet::new(), &["tmp"])?;
        drop(pending);
        self.sweep()
    }
}

pub struct Writing {
    _held: Arc<()>,
}

pub struct Turn<'a> {
    collection: &'a Collection,
    _writing: Writing,
    _taken: TurnTaken<'a>,
}

impl Turn<'_> {
    #[must_use]
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.collection.snapshot()
    }

    #[must_use]
    pub fn losses(&self) -> u64 {
        self.collection.losses.load(Ordering::SeqCst)
    }

    pub fn publish(self, mut manifest: Manifest) -> Result<Arc<Snapshot>, Failure> {
        let collection = self.collection;
        let before = collection.snapshot();
        manifest.number = next_number(collection.files.as_ref(), &collection.folder, before.manifest().number)?;
        manifest.format = FORMAT;
        manifest.next = collection.fresh.load(Ordering::SeqCst);
        let next = Arc::new(before.next(collection.working(), &collection.folder, manifest)?);
        let linked = publish(collection.files.as_ref(), &collection.folder, next.manifest())?;
        locked(&collection.issued).push(Arc::downgrade(&next));
        *locked(&collection.current) = Arc::clone(&next);
        let named: HashSet<String> = next.manifest().names().into_iter().collect();
        locked(&collection.pending).retain(|name| !named.contains(name));
        linked.settle()?;
        Ok(next)
    }
}

fn tracked<T>(collection: &Collection, name: &str, act: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    locked(&collection.pending).insert(name.to_owned());
    match act() {
        Ok(value) => Ok(value),
        Err(failure) => {
            locked(&collection.pending).remove(name);
            Err(failure)
        }
    }
}

const fn swept(manifest: &Manifest) -> &'static [&'static str] {
    let names_none = manifest.segments.is_empty() && manifest.catalogs.is_empty() && manifest.pages.is_empty();
    if manifest.lacking && names_none { &[] } else { &["", "seg", "catalog", "pages"] }
}

fn current(folder: &Path, resumed: Resumed) -> Result<Resumed, Failure> {
    let Manifest { number, format, .. } = resumed.manifest;
    if number == 0 || format == FORMAT {
        return Ok(resumed);
    }
    Err(Failure::Refused {
        path: folder.join(name(number)),
        reason: "the store is of another format: delete it and sync anew".to_owned(),
    })
}

fn next_number(files: &dyn Files, folder: &Path, after: u64) -> Result<u64, Failure> {
    let listed = files.list(folder)?;
    let mut number = after;
    for _ in 0..=listed.len() {
        number = number.checked_add(1).ok_or_else(|| Failure::Refused {
            path: folder.join(name(number)),
            reason: "the manifest numbers have reached their end: start a new store".to_owned(),
        })?;
        if !listed.iter().any(|entry| *entry == name(number)) {
            break;
        }
    }
    Ok(number)
}
