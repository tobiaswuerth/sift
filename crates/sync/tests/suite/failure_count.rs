use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_store::files::Files;
use sift_store::manifest::{FORMAT, Manifest, Segment, lex_name};
use sift_store::publish::publish;
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn refused(count: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("ok.txt", "a readable note");
    let paths: Vec<String> = (0..count).map(|number| format!("bad/b{number:03}.txt")).collect();
    for path in &paths {
        kit.tree.put(path, "unreadable");
    }
    let refused: Vec<&str> = paths.iter().map(String::as_str).collect();
    kit.tree.refuse(&refused);
    Ok(kit)
}

#[test]
fn a_sync_keeps_the_first_hundred_failures_by_path_and_counts_all() -> Tested {
    let kit = refused(150)?;
    let report = kit.sync()?;
    assert_eq!(report.failures, 150);
    assert_eq!(report.failed.len(), 100);
    let paths: Vec<&str> = report.failed.iter().map(|skipped| skipped.path.as_str()).collect();
    let expected: Vec<String> = (0..100).map(|number| format!("bad/b{number:03}.txt")).collect();
    assert_eq!(paths, expected);
    assert!(
        report.failed.iter().all(|skipped| skipped.reason.contains("access is denied")),
        "{:?}",
        report.failed.first()
    );
    assert_eq!(report.added, 1);
    Ok(())
}

#[test]
fn a_hundred_failures_are_all_kept_and_fewer_are_counted_exactly() -> Tested {
    let hundred = refused(100)?.sync()?;
    assert_eq!((hundred.failures, hundred.failed.len()), (100, 100));
    let three = refused(3)?.sync()?;
    assert_eq!((three.failures, three.failed.len()), (3, 3));
    let none = refused(0)?.sync()?;
    assert_eq!((none.failures, none.failed.len()), (0, 0));
    Ok(())
}

#[test]
fn the_kept_failures_are_the_first_by_path_whatever_the_order_they_happen_in() -> Tested {
    let kit = refused(120)?;
    kit.tree.stall(Duration::from_millis(0));
    let report = kit.sync()?;
    let mut sorted = report.failed.clone();
    sorted.sort();
    assert_eq!(report.failed, sorted);
    assert_eq!(report.failed.first().map(|skipped| skipped.path.as_str()), Some("bad/b000.txt"));
    assert_eq!(report.failed.last().map(|skipped| skipped.path.as_str()), Some("bad/b099.txt"));
    Ok(())
}

#[test]
fn a_sync_names_the_first_hundred_store_files_left_out_and_counts_all() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(sift_testkit::clock::Still::default());
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    let segments: Vec<Segment> = (0..130).map(|id| Segment { id, rows: 1, ..Segment::default() }).collect();
    let manifest = Manifest { number: 1, segments, format: FORMAT, lacking: true, ..Manifest::default() };
    let held: Arc<dyn Files> = Arc::<Memory>::clone(&files);
    publish(held.as_ref(), Path::new("store"), &manifest)?.settle()?;
    let kit = Kit::over(Arc::clone(&files), Arc::new(Tree::default()), Arc::clone(&clock))?;
    let report = kit.sync()?;
    assert_eq!((report.losses, report.lost.len()), (130, 100));
    let first = Path::new("store").join(lex_name(0)).display().to_string();
    assert_eq!(report.lost.first().map(|lost| lost.path.as_str()), Some(first.as_str()));
    assert!(report.lost.iter().all(|lost| lost.reason == "is missing"), "{:?}", report.lost.first());
    assert!(!kit.collection.snapshot().manifest().lacking);
    Ok(())
}

#[test]
fn a_sync_names_the_first_hundred_skipped_files_and_counts_all() -> Tested {
    let kit = Kit::new()?;
    let paths: Vec<String> = (0..130).map(|number| format!("skip/s{number:03}.bin")).collect();
    for path in &paths {
        kit.tree.put(path, "not read");
    }
    kit.tree.put("ok.txt", "a readable note");
    let report = kit.sync()?;
    assert_eq!((report.skipped, report.skipped_files.len(), report.added), (130, 100, 1));
    assert_eq!(report.skipped_files.first().map(|skipped| skipped.path.as_str()), Some("skip/s000.bin"));
    assert_eq!(report.skipped_files.last().map(|skipped| skipped.path.as_str()), Some("skip/s099.bin"));
    assert!(report.skipped_files.iter().all(|skipped| skipped.reason.contains("is not a format sift reads")));
    Ok(())
}
