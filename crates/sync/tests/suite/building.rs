use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_store::disk::SystemClock;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_sync::Plan;
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::support::{ROOMS, plan, put, run, segments};

type Tested = Result<(), Box<dyn std::error::Error>>;

const DOCUMENTS: usize = 160;
const BATCH: usize = 8;
const THREADS: usize = 4;
const INDEX: usize = 4;
const LOOKS: usize = 2_000;

#[derive(Default)]
struct Builds {
    open: BTreeSet<PathBuf>,
    most: usize,
}

struct Overseen {
    inner: Arc<Memory>,
    builds: Mutex<Builds>,
}

impl Overseen {
    fn most(&self) -> usize {
        locked(&self.builds).most
    }
}

fn kind(path: &Path) -> Option<&str> {
    path.extension()?.to_str()
}

fn segment(path: &Path) -> PathBuf {
    PathBuf::from(path.file_stem().unwrap_or_default())
}

impl Space for Overseen {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        Ok(0)
    }
}

impl Files for Overseen {
    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        if kind(path) == Some("text") {
            let mut builds = locked(&self.builds);
            builds.open.insert(segment(path));
            builds.most = builds.most.max(builds.open.len());
            drop(builds);
            (0..LOOKS).take_while(|_| self.most() < 2).for_each(|_| std::thread::yield_now());
        }
        self.inner.create(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)?;
        if kind(from) == Some("lex") {
            locked(&self.builds).open.remove(&segment(from));
        }
        Ok(())
    }

    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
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
}

fn most_builds_at_once(room: u64) -> Result<usize, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    let overseen = Arc::new(Overseen { inner: Arc::clone(&files), builds: Mutex::default() });
    let storage: Arc<dyn Files> = Arc::<Overseen>::clone(&overseen);
    let collection = Arc::new(Collection::open(storage, Arc::clone(&clock), Path::new("store"), Arc::new(Alone))?);
    let pool = Pool::start(THREADS, Arc::clone(&clock))?;
    let kit = Kit { files, tree: Arc::new(Tree::default()), clock, pool, collection, converter: None };
    put(&kit, 0, DOCUMENTS);
    let mut rooms = ROOMS;
    rooms[INDEX] = room;
    let report = run(&kit, Plan { rooms, ..plan(BATCH, Duration::from_secs(60)) })?;
    assert_eq!((report.added, segments(&kit)), (160, DOCUMENTS / BATCH));
    Ok(overseen.most())
}

#[test]
fn a_segment_being_built_fills_its_room_until_it_is_written() -> Tested {
    assert_eq!(most_builds_at_once(1)?, 1);
    assert!(most_builds_at_once(u64::MAX)? > 1);
    Ok(())
}
