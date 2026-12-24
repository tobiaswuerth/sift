use std::sync::Arc;
use std::time::Duration;

use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, lex_name};
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::support::{plan, put, segments};

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Unlistable {
    tree: Arc<Tree>,
    folder: &'static str,
}

impl Source for Unlistable {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        assert!(folder != self.folder, "the source broke listing {folder}");
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        self.tree.read(path, from, most)
    }
}

fn broken(kit: &Kit, folder: &'static str) -> String {
    let unlistable = Unlistable { tree: Arc::clone(&kit.tree), folder };
    let ended = sync(&kit.pool, &kit.collection, Arc::new(unlistable), plan(3, Duration::from_secs(60)));
    ended.err().map_or_else(String::new, |failure| failure.to_string())
}

#[test]
fn a_sync_that_breaks_off_removes_no_document_it_did_not_see_and_the_next_goes_on() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a/one.txt", "the first granite note");
    kit.tree.put("z/two.txt", "the second granite note");
    kit.sync()?;
    kit.tree.put("z/three.txt", "a third granite note");
    let reason = broken(&kit, "a");
    assert!(reason.ends_with("the sync stopped on an internal error: the source broke listing a"), "{reason}");
    assert_eq!(kit.found("first")?, ["kit/a/one.txt:1-1"]);
    let report = kit.sync()?;
    assert_eq!((report.removed, report.failures, kit.collection.snapshot().manifest().documents), (0, 0, 3));
    Ok(())
}

#[test]
fn a_healing_sync_that_breaks_off_leaves_the_mark() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a/one.txt", "the first granite note");
    kit.sync()?;
    let marked = Manifest { lacking: true, ..kit.collection.snapshot().manifest().clone() };
    kit.collection.turn().publish(marked)?;
    let reason = broken(&kit, "a");
    assert!(reason.ends_with("the sync stopped on an internal error: the source broke listing a"), "{reason}");
    assert!(kit.collection.snapshot().manifest().lacking, "the mark was cleared by a sync that broke off");
    let report = kit.sync()?;
    assert_eq!((report.failures, kit.collection.snapshot().manifest().lacking), (0, false));
    Ok(())
}

#[test]
fn a_merge_that_breaks_off_ends_the_sync_with_why_and_the_store_stays_whole() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 21);
    kit.sync()?;
    put(&kit, 21, 3);
    let oldest = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    let name = lex_name(oldest);
    let cold = kit.again(&Arc::new(kit.files.faults.restarted()))?;
    cold.files.faults.unwind_on_read(&name, 0);
    let reason = cold.sync().err().map_or_else(String::new, |failure| failure.to_string());
    let broke = format!("the sync stopped on an internal error: the fake files broke on reading `{name}`");
    assert!(reason.ends_with(&broke), "{reason}");
    let after = kit.again(&Arc::new(cold.files.faults.restarted()))?;
    assert_eq!((segments(&after), after.search("ferry", 100_000)?.hits.len()), (8, 24));
    after.sync()?;
    assert_eq!((segments(&after), after.search("ferry", 100_000)?.hits.len()), (1, 24));
    Ok(())
}
