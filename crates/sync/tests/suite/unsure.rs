use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_sched::pool::Job;
use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::{sync, watched};
use sift_testkit::kit::Kit;
use sift_testkit::latch::Latch;
use sift_testkit::memory::refuse_a_read;
use sift_testkit::tree::{Leaf, Tree};

use crate::halfway::holds;
use crate::support::{plan, put, run};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const LIMIT: Duration = Duration::from_secs(4);
const BRIEFLY: Duration = Duration::from_millis(100);
const CANDIDATES: usize = 10_000;
const UNSURE: &str = "aa.txt";
const HELD: &str = "held.txt";

struct Parted {
    tree: Arc<Tree>,
    entered: AtomicUsize,
    opened: Latch,
}

impl Source for Parted {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        self.entered.fetch_add(1, Ordering::SeqCst);
        self.opened.closed_after(LIMIT);
        if path == HELD {
            Latch::default().closed_after(BRIEFLY);
        }
        self.tree.read(path, from, most)
    }
}

fn await_the_free_thread(kit: &Kit) {
    let waiting = Arc::new(Latch::default());
    let releasing = Arc::clone(&waiting);
    let wait = move || {
        waiting.closed_after(LIMIT);
    };
    let jobs: Vec<Job<()>> = vec![Box::new(wait), Box::new(move || releasing.release())];
    let done = kit.pool.urgent(Deadline::within(kit.clock.as_ref(), LIMIT), jobs);
    drop(done);
}

fn text_that_may_be_held(kit: &Kit) -> Result<String, Box<dyn std::error::Error>> {
    let (snapshot, reads) = (kit.collection.snapshot(), || kit.files.faults.reads());
    let looked_up = |text: &String| {
        let before = reads();
        let places = snapshot.places(kit.collection.working(), &ContentHash::of(text.as_bytes()));
        places.is_ok_and(|places| places.is_empty()) && reads() > before
    };
    Ok((0..CANDIDATES).map(|number| format!("barge {number}")).find(looked_up).ok_or("a text")?)
}

#[test]
fn a_file_whose_text_could_not_be_looked_up_is_not_noted_as_held_by_the_sync_that_stops() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    kit.sync()?;
    (0..3).for_each(|number| kit.tree.remove(&format!("docs/d{number:03}.txt")));
    kit.tree.put(UNSURE, &text_that_may_be_held(&kit)?);
    kit.tree.put(HELD, "a held raft");
    let again = kit.again(&kit.files)?;
    refuse_a_read(&again.files.faults, ".text");
    let parted =
        Arc::new(Parted { tree: Arc::clone(&again.tree), entered: AtomicUsize::new(0), opened: Latch::default() });
    let failed = AtomicBool::new(false);
    let hear = |_| {
        if parted.entered.load(Ordering::SeqCst) == 2 && !failed.swap(true, Ordering::SeqCst) {
            parted.opened.release();
            await_the_free_thread(&again);
        }
    };
    let source: Arc<dyn Source> = Arc::<Parted>::clone(&parted);
    let ended = watched(&again.pool, &again.collection, source, plan(3, EVERY), &hear);
    let why = ended.err().map(|failure| failure.to_string());
    assert!(why.as_ref().is_some_and(|why| why.ends_with("the fake files refused this read")), "{why:?}");
    assert!(!holds(&again.collection, UNSURE));
    assert_eq!(again.sync()?.added, 2);
    assert_eq!((again.found("barge")?.len(), again.found("raft")?.len()), (1, 1));
    Ok(())
}

struct Rewritten {
    tree: Arc<Tree>,
    path: &'static str,
    text: &'static str,
    after: u64,
}

impl Source for Rewritten {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if path == self.path && from >= self.after {
            self.tree.put(path, self.text);
        }
        self.tree.read(path, from, most)
    }
}

fn rewritten_and_put_back(kit: &Kit, path: &'static str, texts: [&'static str; 2]) -> Tested {
    let [old, new] = texts;
    kit.tree.put(path, old);
    let first: Option<Leaf> = kit.tree.exchange(path, None);
    kit.tree.exchange(path, first.clone());
    let source = Rewritten { tree: Arc::clone(&kit.tree), path, text: new, after: 0 };
    let report = sync(&kit.pool, &kit.collection, Arc::new(source), plan(3, Duration::from_secs(60)))?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!((kit.found("barge")?.len(), kit.found("raft")?.len()), (0, 1));
    kit.tree.exchange(path, first);
    Ok(())
}

#[test]
fn a_file_rewritten_between_its_listing_and_its_read_is_read_again_when_its_old_version_returns() -> Tested {
    let lines = ["{\"id\": \"a\", \"text\": \"an old barge\"}\n", "{\"id\": \"a\", \"text\": \"a new raft\"}\n"];
    for (path, texts) in [("note.txt", ["an old barge", "a new raft"]), ("data.jsonl", lines)] {
        let kit = Kit::new()?;
        rewritten_and_put_back(&kit, path, texts)?;
        let report = run(&kit, plan(3, EVERY))?;
        assert_eq!((report.changed, report.failures), (1, 0), "{path}");
        assert_eq!((kit.found("barge")?.len(), kit.found("raft")?.len()), (1, 0), "{path}");
        let reads = kit.tree.reads();
        assert_eq!((kit.sync()?.unchanged, kit.tree.reads()), (1, reads), "{path}");
    }
    Ok(())
}
