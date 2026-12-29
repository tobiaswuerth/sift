use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sift_core::hash::ContentHash;
use sift_core::help::Alone;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_store::catalog::{Entry, State};
use sift_store::files::{Draft, Files, Space};
use sift_store::manifest::{Layered, Manifest, catalog_name};
use sift_testkit::catalogs::{encoded, sifted};
use sift_testkit::memory::Memory;

use crate::rig::{FOLDER, Rig, Tested, segment};

struct Counted {
    inner: Arc<Memory>,
    bytes: AtomicU64,
}

impl Space for Counted {}

impl Files for Counted {
    fn length(&self, path: &Path) -> Result<u64, sift_store::failure::Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, sift_store::failure::Failure> {
        self.inner.create(path)
    }

    fn read(
        &self,
        path: &Path,
        from: u64,
        length: u64,
        deadline: Deadline,
    ) -> Result<Vec<u8>, sift_store::failure::Failure> {
        let bytes = self.inner.read(path, from, length, deadline)?;
        self.bytes.fetch_add(wide(bytes.len()), Ordering::SeqCst);
        Ok(bytes)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), sift_store::failure::Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), sift_store::failure::Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), sift_store::failure::Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, sift_store::failure::Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), sift_store::failure::Failure> {
        self.inner.settle(folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), sift_store::failure::Failure> {
        self.inner.erase(folder)
    }
}

#[test]
fn opening_a_collection_reads_no_catalog_path_sieve() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let first = segment(&collection, &["# One\nalpha"])?;
    let id = collection.fresh();
    let entries: Vec<Entry> = (0..4_000_u64)
        .map(|number| Entry {
            path: format!("d/{number:05}.md"),
            state: State::Entered { size: 1, changed: number, content: Some(ContentHash::of(&number.to_le_bytes())) },
        })
        .collect();
    let sieve = sifted(entries.iter().map(|entry| entry.path.as_str()));
    let packed = encoded(&entries)?;
    let imprint = collection.files().place(&catalog_name(id), &packed)?;
    let catalog = vec![Layered { id, imprint }];
    let published =
        collection.turn().publish(Manifest { segments: vec![first], catalogs: catalog, ..Manifest::default() })?;
    drop(published);
    drop(collection);
    let counted = Arc::new(Counted { inner: Arc::clone(&rig.files), bytes: AtomicU64::new(0) });
    let files = Arc::clone(&counted);
    let clock: Arc<dyn Clock> = Arc::<sift_testkit::clock::Still>::clone(&rig.clock);
    let opened = Collection::open(files, clock, Path::new(FOLDER), Arc::new(Alone))?;
    let read = counted.bytes.load(Ordering::SeqCst);
    assert!(read < wide(sieve.len()), "{read} bytes read of {} path sieve bytes", sieve.len());
    assert_eq!(opened.snapshot().catalog().layers().len(), 1);
    let io = opened.working();
    let example = entries.first().ok_or("an entry")?;
    assert_eq!(opened.snapshot().catalog().get(io, &example.path)?, Some(example.clone()));
    Ok(())
}
