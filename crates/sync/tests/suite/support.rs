use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::passages::Policy;
use sift_core::time::Clock;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::{Plan, Report, sync};
use sift_testkit::kit::Kit;
use sift_testkit::memory::{Memory, set_free};
use sift_testkit::spaced::Spaced;
use sift_testkit::tree::Tree;

pub(crate) const ROOMS: [u64; 6] = [2, 1, 1, 1, 1, 1];

pub(crate) fn plan(segment_rows: usize, every: Duration) -> Plan {
    Plan {
        policy: Policy::STANDARD,
        segment_rows,
        segment_bytes: u64::MAX,
        every,
        rooms: ROOMS,
        source: "tree".to_owned(),
        converter: None,
        encoder: None,
        dimensions: None,
        left_out: sift_sync::LeftOutPassages::Stay,
        readers: None,
    }
}

pub(crate) fn put(kit: &Kit, from: usize, count: usize) {
    for number in (from..).take(count) {
        kit.tree.put(&format!("docs/d{number:03}.txt"), &format!("ferry {} cargo", tag(number)));
    }
}

pub(crate) fn tag(number: usize) -> String {
    let letters: String = number
        .to_string()
        .chars()
        .filter_map(|digit| digit.to_digit(10))
        .filter_map(|digit| char::from_digit(digit.saturating_add(10), 36))
        .collect();
    format!("q{letters}")
}

pub(crate) fn segments(kit: &Kit) -> usize {
    kit.collection.snapshot().parts().len()
}

pub(crate) fn rows(kit: &Kit) -> u32 {
    kit.collection.snapshot().parts().iter().map(|part| part.opened.rows.count()).sum()
}

pub(crate) fn vectors(kit: &Kit) -> u32 {
    kit.collection.snapshot().parts().iter().map(|part| sift_index::scan::covered(&part.vectors)).sum()
}

pub(crate) fn sized(kit: &Kit, rows: usize) -> Result<Report, Failure> {
    sync(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan(rows, Duration::from_secs(60)))
}

pub(crate) fn run(kit: &Kit, plan: Plan) -> Result<Report, Failure> {
    sync(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan)
}

pub(crate) fn reopened(files: &Arc<Memory>, clock: &Arc<dyn Clock>) -> Result<Arc<Collection>, Failure> {
    let held: Arc<dyn Files> = Arc::<Memory>::clone(files);
    Ok(Arc::new(Collection::open(held, Arc::clone(clock), Path::new("store"), Arc::new(Alone))?))
}

pub(crate) fn without_room(kit: &Kit) -> Result<Kit, Box<dyn std::error::Error>> {
    let files = Arc::new(kit.files.faults.restarted());
    set_free(&files.faults, 0);
    let storage: Arc<dyn Files> = Arc::new(Spaced { inner: Arc::clone(&files) });
    let collection = Arc::new(Collection::open(storage, Arc::clone(&kit.clock), Path::new("store"), Arc::new(Alone))?);
    let pool = Pool::start(2, Arc::clone(&kit.clock))?;
    Ok(Kit { files, tree: Arc::clone(&kit.tree), clock: Arc::clone(&kit.clock), pool, collection, converter: None })
}
