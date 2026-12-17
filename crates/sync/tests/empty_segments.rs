use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sift_core::passages::Policy;
use sift_store::failure::Failure;
use sift_sync::source::{Listing, Source};
use sift_sync::{Plan, sync};
use sift_testkit::clock::until;
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LIMIT: Duration = Duration::from_secs(20);

/// A tree whose file `held.txt` cannot be read until the test opens the gate.
struct Gated {
    tree: Arc<Tree>,
    open: Arc<AtomicBool>,
}

impl Source for Gated {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Vec<u8>, Failure> {
        let started = Instant::now();
        until(|| path != "held.txt" || self.open.load(Ordering::SeqCst) || started.elapsed() > LIMIT);
        self.tree.read(path, from, most)
    }
}

#[test]
fn a_periodic_publish_of_a_segment_without_any_row_or_entry_publishes_it_without_a_catalog_layer() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.jsonl", "\n\n");
    kit.tree.put("held.txt", "ferry cargo");
    let open = Arc::new(AtomicBool::new(false));
    let source = Arc::new(Gated { tree: Arc::clone(&kit.tree), open: Arc::clone(&open) });
    let plan = Plan {
        policy: Policy::STANDARD,
        segment_rows: 0,
        every: Duration::from_millis(5),
        rooms: [2, 1, 1, 1, 1],
        source: "tree".to_owned(),
    };
    let report = std::thread::scope(|scope| {
        let running = scope.spawn(|| sync(&kit.pool, &kit.collection, source, plan));
        let started = Instant::now();
        until(|| !kit.collection.snapshot().parts().is_empty() || started.elapsed() > LIMIT);
        open.store(true, Ordering::SeqCst);
        running.join()
    });
    let report = report.map_err(|_| "the sync panicked")??;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(kit.collection.snapshot().manifest().documents, 1);
    Ok(())
}
