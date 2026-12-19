use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_sync::sync;
use sift_testkit::clock::until;
use sift_testkit::kit::Kit;

use crate::empty_segments::Gated;
use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LIMIT: Duration = Duration::from_secs(20);

#[test]
fn a_duplicate_of_a_pending_document_is_not_claimed_again_after_a_midway_publish() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("seed.txt", "stored granite");
    kit.sync()?;
    let before = kit.collection.snapshot().manifest().number;
    kit.tree.put("a.txt", "shared note");
    kit.tree.put("b.txt", "shared note");
    kit.tree.put("z.txt", "stored granite");
    let open = Arc::new(AtomicBool::new(false));
    let source = Arc::new(Gated {
        tree: Arc::clone(&kit.tree),
        open: Arc::clone(&open),
        clock: Arc::clone(&kit.clock),
        held: "b.txt",
    });
    let report = std::thread::scope(|scope| {
        let running = scope.spawn(|| sync(&kit.pool, &kit.collection, source, plan(10, Duration::from_millis(5))));
        let deadline = Deadline::within(kit.clock.as_ref(), LIMIT);
        until(|| kit.collection.snapshot().manifest().number > before || deadline.passed(kit.clock.as_ref()));
        open.store(true, Ordering::SeqCst);
        running.join()
    });
    let report = report.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
    assert_eq!((report.added, report.passages, report.failures), (3, 1, 0));
    let hashes: u32 = kit.collection.snapshot().parts().iter().map(|part| part.opened.texts.hashes().count()).sum();
    assert_eq!(hashes, 2);
    Ok(())
}
