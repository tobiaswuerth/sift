use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_search::answer::{Learned, Request};
use sift_search::search_counted;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_first_search_does_not_load_paths_for_results_it_does_not_place() -> Tested {
    let kit = Kit::new()?;
    for number in 0..128 {
        kit.tree.put(&format!("doc{number:03}.md"), &format!("zebra herd {number}"));
    }
    kit.sync()?;
    let files = Arc::clone(&kit.files);
    let tree = Arc::clone(&kit.tree);
    let clock = Arc::clone(&kit.clock);
    drop(kit);
    let fresh = Kit::over(files, tree, clock)?;
    let deadline = Deadline::within(fresh.clock.as_ref(), Duration::from_secs(30));
    let counted =
        search_counted(&fresh.pool, &fresh.scopes(), &Request::one("zebra", 120), deadline, &Learned::default())?;
    let placed = counted.answer.hits.len();
    assert_eq!((placed, counted.counts.pointers), (4, 4));
    Ok(())
}
