use std::sync::Arc;
use std::time::Duration;

use sift_core::num::wide;
use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listing, Source};
use sift_testkit::kit::{Kit, synced_in_order};
use sift_testkit::latch::Latch;
use sift_testkit::tree::Tree;

const PATIENCE: Duration = Duration::from_millis(100);
const WORDS: [&str; 6] = ["alder", "birch", "cedar", "elder", "hazel", "maple"];

struct FirstReadLast {
    tree: Arc<Tree>,
    another: Latch,
}

impl Source for FirstReadLast {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if path == "0.md" {
            self.another.closed_after(PATIENCE);
        }
        let read = self.tree.read(path, from, most);
        if path == "3.md" {
            self.another.release();
        }
        read
    }
}

#[test]
fn documents_synced_in_order_lie_in_the_order_of_their_paths_though_the_first_is_the_slowest_to_read()
-> Result<(), Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for (number, word) in WORDS.iter().enumerate() {
        kit.tree.put(&format!("{number}.md"), word);
    }
    let source = Arc::new(FirstReadLast { tree: Arc::clone(&kit.tree), another: Latch::default() });
    let report = synced_in_order(&kit, source)?;
    let (io, snapshot) = (kit.collection.bulk(), kit.collection.snapshot());
    let mut laid = Vec::new();
    for part in snapshot.parts() {
        let spans = part.opened.rows.spans(io, 0..part.opened.rows.count())?;
        laid.extend(part.opened.passages(io, &spans)?);
    }
    assert_eq!((report.passages, laid), (wide(WORDS.len()), WORDS.map(str::to_owned).to_vec()));
    Ok(())
}
