use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::sync;
use sift_testkit::clock::until;
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LIMIT: Duration = Duration::from_secs(20);

pub(crate) struct Gated {
    pub(crate) tree: Arc<Tree>,
    pub(crate) open: Arc<AtomicBool>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) held: &'static str,
}

impl Source for Gated {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let deadline = Deadline::within(self.clock.as_ref(), LIMIT);
        until(|| path != self.held || self.open.load(Ordering::SeqCst) || deadline.passed(self.clock.as_ref()));
        self.tree.read(path, from, most)
    }
}

#[test]
fn a_periodic_publish_of_a_segment_without_any_row_or_entry_publishes_it_without_a_catalog_layer() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.jsonl", "\n\n");
    kit.tree.put("held.txt", "ferry cargo");
    let open = Arc::new(AtomicBool::new(false));
    let source = Arc::new(Gated {
        tree: Arc::clone(&kit.tree),
        open: Arc::clone(&open),
        clock: Arc::clone(&kit.clock),
        held: "held.txt",
    });
    let report = std::thread::scope(|scope| {
        let running = scope.spawn(|| sync(&kit.pool, &kit.collection, source, plan(0, Duration::from_millis(5))));
        let deadline = Deadline::within(kit.clock.as_ref(), LIMIT);
        until(|| !kit.collection.snapshot().parts().is_empty() || deadline.passed(kit.clock.as_ref()));
        open.store(true, Ordering::SeqCst);
        running.join()
    });
    let report = report.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!(kit.collection.snapshot().manifest().documents, 1);
    Ok(())
}
