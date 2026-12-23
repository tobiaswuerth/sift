use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_sched::pool::{Naps, Pool, spawned};
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_store::manifest::text_name;
use sift_sync::{Plan, ROOMS, sync};
use sift_testkit::clock::until;
use sift_testkit::memory::stalled_write;
use sift_testkit::tree::Tree;

use crate::rig::Rig;
use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

const PATIENCE: Duration = Duration::from_millis(20);

fn full() -> Failure {
    Failure::Refused { path: "disk".into(), reason: "it is full".to_owned() }
}

#[test]
fn a_sync_that_fails_while_a_step_of_it_still_runs_says_both() -> Tested {
    let rig = Rig::new()?;
    (0..4).for_each(|number| rig.tree.put(&format!("notes/{number}.txt"), &format!("ferry {number}")));
    let naps = Naps { idle: Duration::from_millis(1), patience: PATIENCE };
    let pool = Pool::paced(2, Arc::new(SystemClock::default()), naps, &|name, work| spawned(&name, work).map(drop))?;
    let build = stalled_write(&rig.files.inner.faults, ".lex");
    let begun = Arc::clone(&build);
    rig.files.arm(
        "MANIFEST-",
        0,
        Box::new(move || {
            until(|| begun.met());
            Err(full())
        }),
    );
    let planned = Plan { source: "notes".to_owned(), rooms: ROOMS, ..plan(2, Duration::from_millis(1)) };
    let ended = sync(&pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), planned);
    build.end();
    pool.close()?;
    let reason = "disk: it is full; a step of the work still ran 20ms after it was to end: sync again".to_owned();
    assert_eq!(ended.err(), Some(Failure::Refused { path: Path::new("notes").to_owned(), reason }));
    Ok(())
}

#[test]
fn a_sync_that_meets_a_damaged_file_while_a_step_still_runs_leaves_the_file_out_and_starts_over() -> Tested {
    let rig = Rig::new()?;
    rig.tree.put("notes/old.txt", "granite old");
    assert_eq!(rig.sync(2)?.added, 1);
    let old = rig.collection.snapshot().manifest().segments.first().ok_or("a segment")?.id;
    let lost = Path::new("store").join(text_name(old));
    rig.files.inner.faults.damage(&lost, 30);
    (0..4).for_each(|number| rig.tree.put(&format!("notes/{number}.txt"), &format!("ferry {number}")));
    let naps = Naps { idle: Duration::from_millis(1), patience: PATIENCE };
    let pool = Pool::paced(3, Arc::new(SystemClock::default()), naps, &|name, work| spawned(&name, work).map(drop))?;
    let build = stalled_write(&rig.files.inner.faults, ".lex");
    let (begun, met) = (Arc::clone(&build), Failure::Damaged(lost));
    rig.files.arm(
        "MANIFEST-",
        0,
        Box::new(move || {
            until(|| begun.met());
            Err(met)
        }),
    );
    let ended = sync(
        &pool,
        &rig.collection,
        Arc::<Tree>::clone(&rig.tree),
        Plan { rooms: ROOMS, ..plan(2, Duration::from_millis(1)) },
    );
    build.end();
    pool.close()?;
    let snapshot = rig.collection.snapshot();
    assert_eq!(ended.map(|report| report.failures), Ok(0));
    assert_eq!((snapshot.manifest().documents, snapshot.manifest().lacking), (5, false));
    assert_eq!(snapshot.parts().iter().filter(|part| part.opened.id == old).count(), 0);
    Ok(())
}
