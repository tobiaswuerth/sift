use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_store::catalog::{Exhausted, Trial};
use sift_store::failure::Failure;
use sift_store::manifest::Conversion;
use sift_sync::claims::{Claimed, Claims, Mishap};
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

#[test]
fn a_content_is_claimed_once_and_awaited_until_its_segment_is_released() -> Tested {
    let claims = Claims::default();
    let [one, two, three] = [b"one", b"two", b"six"].map(|bytes| ContentHash::of(bytes));
    let taken = [claims.take(&one, || Ok(false))?, claims.take(&one, || Ok(false))?, claims.take(&two, || Ok(true))?];
    assert_eq!(taken, [true, false, false]);
    assert_eq!((claims.of(&one), claims.of(&two), claims.held()), (Claimed::Pending, Claimed::Never, 1));
    let lost = Failure::Missing(PathBuf::from("store/seg/7"));
    assert_eq!(claims.take(&three, || Err(lost.clone())), Err(lost));
    assert_eq!((claims.of(&three), claims.held()), (Claimed::Never, 1));
    claims.seal(7, &[one]);
    assert_eq!((claims.of(&one), claims.release(&[8]).len(), claims.held()), (Claimed::Pending, 0, 1));
    assert_eq!(claims.release(&[8, 7]), HashSet::from([one]));
    assert_eq!((claims.of(&one), claims.held()), (Claimed::Never, 0));
    Ok(())
}

#[test]
fn a_content_whose_conversion_failed_is_not_claimed_again_and_keeps_its_reason() -> Tested {
    let claims = Claims::default();
    let content = ContentHash::of(b"broken");
    assert!(claims.take(&content, || Ok(false))?);
    let converter = Conversion { name: "alpha".to_owned(), version: 1 };
    let trial = Some(Trial { converter, exhausted: Some(Exhausted::Memory { bytes: 9 }) });
    let mishap = Mishap { reason: "this file was refused".to_owned(), trial };
    claims.fail(&content, mishap.clone());
    assert_eq!(claims.of(&content), Claimed::Failed(mishap));
    assert!(!claims.take(&content, || Ok(false))?);
    assert_eq!((claims.release(&[0]).len(), claims.held()), (0, 1));
    Ok(())
}
