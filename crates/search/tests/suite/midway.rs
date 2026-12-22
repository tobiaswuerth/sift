use std::sync::Arc;
use std::time::Duration;

use sift_sync::source::Source;
use sift_testkit::clock::until;
use sift_testkit::gated::Gated;
use sift_testkit::kit::{filled, synced_from};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const HELD: &str = "new/held.txt";

#[test]
fn a_sync_killed_after_it_published_its_first_new_documents_shows_each_document_old_or_new() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    for name in ["a", "b", "c"] {
        kit.tree.put(&format!("new/{name}.txt"), &format!("amber note {name}"));
    }
    kit.tree.put(HELD, "garnet note");
    kit.tree.remove("notes/mfa.txt");
    let files = Arc::new(kit.files.faults.restarted());
    let dying = kit.again(&files)?;
    let gated = Arc::new(Gated::holding(Arc::clone(&kit.tree), HELD));
    let source: Arc<dyn Source> = Arc::<Gated>::clone(&gated);
    let ended = std::thread::scope(|scope| {
        let running = scope.spawn(|| synced_from(&dying, source, EVERY));
        until(|| dying.found("amber").is_ok_and(|found| found.len() == 3));
        files.faults.crash_at(files.faults.changes());
        gated.open();
        running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    });
    assert_eq!(ended.err().map(|failure| failure.to_string().ends_with("the process crashed")), Some(true));
    let after = kit.again(&Arc::new(files.faults.restarted()))?;
    assert_eq!(after.found("amber")?.len(), 3);
    assert_eq!(after.found("helpdesk")?, ["kit/notes/mfa.txt:1-3"]);
    assert_eq!(after.found("garnet")?.len(), 0);
    assert_eq!(after.sync()?.added, 1);
    assert_eq!(after.found("amber")?.len(), 3);
    assert_eq!(after.found("garnet")?, ["kit/new/held.txt:1-1"]);
    assert_eq!(after.found("helpdesk")?.len(), 0);
    Ok(())
}
