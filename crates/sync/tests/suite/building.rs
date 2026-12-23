use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::num::far;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_store::clock::SystemClock;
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
const LOOKS: usize = 20_000;
const MOST_UNDER_WAY: usize = (THREADS + 2) * BATCH;

struct Overseen {
    inner: Arc<Memory>,
    tree: Arc<Tree>,
    looks: usize,
    begun: AtomicBool,
    read: AtomicUsize,
}

impl Overseen {
    fn reads(&self) -> usize {
        far(self.tree.reads())
    }
}

fn hold_the_first_build(sync: &Overseen) {
    if !sync.begun.swap(true, Ordering::SeqCst) {
        (0..sync.looks).take_while(|_| sync.reads() < DOCUMENTS).for_each(|_| std::thread::yield_now());
        sync.read.store(sync.reads(), Ordering::SeqCst);
    }
}

impl Space for Overseen {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        Ok(0)
    }
}

impl Files for Overseen {
    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        if path.extension().is_some_and(|kind| kind == "text") {
            hold_the_first_build(self);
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

fn read_while_the_first_build_ran(room: u64, looks: usize) -> Result<usize, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    let tree = Arc::new(Tree::default());
    let overseen = Arc::new(Overseen {
        inner: Arc::clone(&files),
        tree: Arc::clone(&tree),
        looks,
        begun: AtomicBool::default(),
        read: AtomicUsize::default(),
    });
    let storage: Arc<dyn Files> = Arc::<Overseen>::clone(&overseen);
    let collection = Arc::new(Collection::open(storage, Arc::clone(&clock), Path::new("store"), Arc::new(Alone))?);
    let pool = Pool::start(THREADS, Arc::clone(&clock))?;
    let kit = Kit { files, tree, clock, pool, collection, converter: None };
    put(&kit, 0, DOCUMENTS);
    let mut rooms = ROOMS;
    rooms[INDEX] = room;
    let report = run(&kit, Plan { rooms, ..plan(BATCH, Duration::from_secs(60)) })?;
    assert_eq!((report.added, segments(&kit), overseen.reads()), (160, DOCUMENTS / BATCH, DOCUMENTS));
    Ok(overseen.read.load(Ordering::SeqCst))
}

#[test]
fn a_segment_being_built_fills_its_room_so_that_the_sync_reads_no_further_until_it_is_written() -> Tested {
    let read = read_while_the_first_build_ran(1, LOOKS)?;
    assert!((BATCH..=MOST_UNDER_WAY).contains(&read), "{read}");
    assert_eq!(read_while_the_first_build_ran(u64::MAX, usize::MAX)?, DOCUMENTS);
    Ok(())
}
