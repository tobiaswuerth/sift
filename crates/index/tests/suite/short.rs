use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_index::rows::Rows;
use sift_index::texts::Texts;
use sift_store::cache::Cache;
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Io, Space};
use sift_testkit::memory::Memory;

use crate::lexicon::{key, row};
use crate::rig::{Rig, Tested, segment, text_path};

struct Clipped {
    inner: Arc<Memory>,
    clipping: AtomicBool,
}

impl Space for Clipped {}

impl Files for Clipped {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let mut bytes = self.inner.read(path, from, length, deadline)?;
        if self.clipping.load(Ordering::SeqCst) {
            bytes.pop();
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
fn a_read_that_returns_fewer_bytes_than_asked_is_damaged_never_a_shorter_table() -> Tested {
    let rig = Rig::new();
    let collection: Collection = rig.collection()?;
    let made = segment(&collection, &["# One\nalpha\n", "# Two\nbeta\n"])?;
    rig.lexed("rows.lex", (0..5).map(|number| row(0, 1, number, &[("a", 1)])).collect())?;
    let clipped = Clipped { inner: Arc::clone(&rig.files), clipping: AtomicBool::new(false) };
    let cache = Cache::new(0);
    let io = Io { files: &clipped, cache: &cache, deadline: rig.io().deadline };
    let container = Arc::new(Container::open(io, Path::new("rows.lex"))?);
    let table = Rows::open(io, container)?;
    let texts = Texts::open(io, &text_path(made.id))?;
    assert_eq!(table.keyed(io, 0..5)?.len(), 5);
    assert_eq!(texts.hashes().at(io, 0..2)?.len(), 2);
    clipped.clipping.store(true, Ordering::SeqCst);
    let damaged = |path: &str| Err(Failure::Damaged(PathBuf::from(path)));
    assert_eq!(table.keyed(io, 0..5).map(|held| held.len()), damaged("rows.lex"));
    assert_eq!(table.places(io, 0..5).map(|held| held.len()), damaged("rows.lex"));
    assert_eq!(table.keys().at(io, 0..5).map(|held| held.len()), damaged("rows.lex"));
    assert_eq!(table.keys().find(io, &key(3)), Err(Failure::Damaged(PathBuf::from("rows.lex"))));
    let path = text_path(made.id).to_string_lossy().into_owned();
    assert_eq!(texts.hashes().at(io, 0..2).map(|held| held.len()), damaged(&path));
    assert_eq!(
        texts.hashes().find(io, ContentHash::of(b"# One\nalpha\n").bytes()),
        Err(Failure::Damaged(PathBuf::from(&path)))
    );
    Ok(())
}
