use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_index::collection::{Collection, forsaken};
use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, text_name};
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Losing {
    tree: Arc<Tree>,
    files: Arc<Memory>,
    collection: Arc<Collection>,
    lost: PathBuf,
    done: AtomicBool,
}

impl Source for Losing {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        if !self.done.swap(true, Ordering::SeqCst) {
            self.files.faults.damage(&self.lost, 30);
            let failure = Failure::Damaged(self.lost.clone());
            if !forsaken(&self.collection, &failure, self.collection.working().deadline) {
                return Err(failure);
            }
        }
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        self.tree.read(path, from, most)
    }
}

fn text_of(kit: &Kit, place: usize) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let snapshot = kit.collection.snapshot();
    let segment = snapshot.manifest().segments.get(place).ok_or("a segment")?;
    Ok(Path::new("store").join(text_name(segment.id)))
}

#[test]
fn a_file_lost_while_a_healing_sync_runs_leaves_the_mark_for_the_next() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("old.txt", "an old granite note");
    kit.sync()?;
    kit.tree.put("new.txt", "a new granite note");
    kit.sync()?;
    let (first, second) = (text_of(&kit, 0)?, text_of(&kit, 1)?);
    kit.files.faults.damage(&first, 30);
    assert!(forsaken(&kit.collection, &Failure::Damaged(first), kit.collection.working().deadline));
    let losing = Losing {
        tree: Arc::clone(&kit.tree),
        files: Arc::clone(&kit.files),
        collection: Arc::clone(&kit.collection),
        lost: second,
        done: AtomicBool::new(false),
    };
    let report = sync(&kit.pool, &kit.collection, Arc::new(losing), plan(3, Duration::from_secs(60)))?;
    let marked = kit.collection.snapshot();
    assert_eq!((report.failures, marked.manifest().lacking, kit.collection.turn().losses()), (0, true, 2));
    let again = kit.sync()?;
    let healed = kit.collection.snapshot();
    assert_eq!((again.failures, healed.manifest().lacking, healed.damaged().len()), (0, false, 0));
    assert_eq!(kit.found("granite")?.len(), 2);
    Ok(())
}

#[test]
fn a_healing_sync_that_a_failed_step_stopped_keeps_the_mark_for_the_next() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("old.txt", "an old granite note");
    kit.sync()?;
    let first = text_of(&kit, 0)?;
    kit.files.faults.damage(&first, 30);
    assert!(forsaken(&kit.collection, &Failure::Damaged(first), kit.collection.working().deadline));
    let marked = kit.collection.snapshot().manifest().clone();
    assert!(kit.collection.turn().publish(marked)?.manifest().lacking);
    kit.tree.put("new.txt", "a new granite note");
    let dry_files = Arc::new(kit.files.faults.restarted());
    let dry = kit.again(&dry_files)?;
    let begin = dry_files.faults.changes();
    dry.sync()?;
    assert!(begin < dry_files.faults.changes());
    let refused_files = Arc::new(kit.files.faults.restarted());
    refused_files.faults.refuse_at(begin);
    let refused = kit.again(&refused_files)?;
    let failure = refused.sync();
    assert!(matches!(failure, Err(Failure::Refused { .. })));
    assert!(refused.collection.snapshot().manifest().lacking);
    let again = refused.sync()?;
    let healed = refused.collection.snapshot();
    assert_eq!((again.failures, healed.manifest().lacking, healed.damaged().len()), (0, false, 0));
    assert_eq!(refused.found("granite")?.len(), 2);
    Ok(())
}

#[test]
fn a_sync_with_nothing_to_change_still_ends_the_lack_it_met() -> Tested {
    let kit = Kit::new()?;
    let marked = Manifest { lacking: true, ..kit.collection.snapshot().manifest().clone() };
    assert!(kit.collection.turn().publish(marked)?.manifest().lacking);
    let report = kit.sync()?;
    let healed = kit.collection.snapshot();
    assert_eq!((report.added, report.passages, healed.manifest().lacking), (0, 0, false));
    Ok(())
}

#[test]
fn a_damaged_file_that_a_hurried_search_could_not_prove_is_healed_by_the_next_sync() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("old.txt", "an old granite note");
    kit.sync()?;
    let file = text_of(&kit, 0)?;
    kit.files.faults.damage(&file, 30);
    let hurried = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    assert!(!forsaken(&kit.collection, &Failure::Damaged(file), hurried));
    kit.sync()?;
    let healed = kit.collection.snapshot();
    assert_eq!((healed.manifest().lacking, healed.damaged().len(), kit.collection.turn().losses()), (false, 0, 1));
    assert_eq!(kit.found("granite")?, ["kit/old.txt:1-1"]);
    Ok(())
}
