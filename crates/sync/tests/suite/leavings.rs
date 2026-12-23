use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_index::collection::Collection;
use sift_sched::pool::{Naps, Pool, spawned};
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_sync::merge::{Fold, folded};
use sift_sync::{Plan, ROOMS, Report, sync};
use sift_testkit::clock::until;
use sift_testkit::kit::Kit;
use sift_testkit::memory::{Faults, stalled_write};
use sift_testkit::tree::Tree;

use crate::numberless::put_void;
use crate::rig::Rig;
use crate::support::{plan, put};
use crate::withheld::synced;

type Tested = Result<(), Box<dyn std::error::Error>>;
type Synced = fn(&Kit) -> Result<Report, Failure>;

const QUARTERS: usize = 4;
const EVERY: Duration = Duration::from_millis(1);

fn worded(kit: &Kit) -> Result<Report, Failure> {
    sync(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan(3, EVERY))
}

fn leavings(collection: &Collection, faults: &Faults) -> Vec<PathBuf> {
    let snapshot = collection.snapshot();
    let named: Vec<PathBuf> = snapshot.manifest().names().iter().map(|name| collection.folder().join(name)).collect();
    faults.paths().into_iter().filter(|path| !named.contains(path)).collect()
}

fn grown() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    put(&kit, 0, 7);
    synced(&kit)?;
    put(&kit, 7, 4);
    put_void(&kit, 2);
    kit.tree.remove("docs/d001.txt");
    Ok(kit)
}

fn assert_tidy(first: u64, synced: Synced) -> Tested {
    let kit = grown()?;
    let whole = kit.again(&Arc::new(kit.files.faults.restarted()))?;
    synced(&whole)?;
    whole.collection.files().clear()?;
    let changes = whole.files.faults.changes();
    assert!(changes > 8, "{changes}");
    let mut failed = 0_u32;
    for refused in (first..changes).step_by(QUARTERS) {
        let refusing = kit.again(&Arc::new(kit.files.faults.restarted()))?;
        refusing.files.faults.refuse_at(refusing.files.faults.changes().saturating_add(refused));
        let ended = synced(&refusing);
        failed = failed.saturating_add(u32::from(ended.is_err()));
        let filing = refusing.collection.files();
        filing.clear().or_else(|_refused| filing.clear())?;
        let left = leavings(&refusing.collection, &refusing.files.faults);
        assert_eq!(left, Vec::<PathBuf>::new(), "{refused}: {ended:?}");
    }
    assert!(failed > 1, "only {failed} syncs failed");
    Ok(())
}

#[test]
fn a_sync_of_words_refused_every_fourth_write_from_the_first_leaves_no_file_that_no_state_names() -> Tested {
    assert_tidy(0, worded)
}

#[test]
fn a_sync_of_words_refused_every_fourth_write_from_the_second_leaves_no_file_that_no_state_names() -> Tested {
    assert_tidy(1, worded)
}

#[test]
fn a_sync_of_words_refused_every_fourth_write_from_the_third_leaves_no_file_that_no_state_names() -> Tested {
    assert_tidy(2, worded)
}

#[test]
fn a_sync_of_words_refused_every_fourth_write_from_the_fourth_leaves_no_file_that_no_state_names() -> Tested {
    assert_tidy(3, worded)
}

#[test]
fn a_sync_with_a_model_refused_every_fourth_write_from_the_first_leaves_no_file_that_no_state_names() -> Tested {
    assert_tidy(0, synced)
}

#[test]
fn a_sync_with_a_model_refused_every_fourth_write_from_the_second_leaves_no_file_that_no_state_names() -> Tested {
    assert_tidy(1, synced)
}

#[test]
fn a_sync_with_a_model_refused_every_fourth_write_from_the_third_leaves_no_file_that_no_state_names() -> Tested {
    assert_tidy(2, synced)
}

#[test]
fn a_sync_with_a_model_refused_every_fourth_write_from_the_fourth_leaves_no_file_that_no_state_names() -> Tested {
    assert_tidy(3, synced)
}

#[test]
fn a_failed_sync_leaves_the_files_of_a_state_that_a_search_still_reads() -> Tested {
    let rig = Rig::new()?;
    (0..3).for_each(|number| rig.tree.put(&format!("notes/{number}.txt"), &format!("ferry {number}")));
    rig.sync(2)?;
    let read = rig.collection.snapshot();
    let names = read.manifest().names();
    (0..3).for_each(|number| rig.tree.put(&format!("notes/{number}.txt"), &format!("cargo {number}")));
    rig.sync(2)?;
    let full = Failure::Refused { path: "disk".into(), reason: "it is full".to_owned() };
    let refusing = full.clone();
    rig.files.arm("tmp", 0, Box::new(move || Err(refusing)));
    rig.tree.put("notes/9.txt", "a last cargo");
    assert_eq!(rig.sync(2).err(), Some(full));
    rig.collection.files().clear()?;
    let held: Vec<PathBuf> = rig.files.inner.faults.paths();
    let files = names.iter().filter(|name| name.starts_with("seg")).map(|name| Path::new("store").join(name));
    assert_eq!(files.filter(|path| !held.contains(path)).collect::<Vec<_>>(), Vec::<PathBuf>::new());
    drop(read);
    Ok(())
}

#[test]
fn what_a_step_that_outlived_its_sync_still_writes_stays_until_that_step_has_ended() -> Tested {
    let rig = Rig::new()?;
    (0..4).for_each(|number| rig.tree.put(&format!("notes/{number}.txt"), &format!("ferry {number}")));
    let naps = Naps { idle: EVERY, patience: Duration::from_millis(20) };
    let pool = Pool::paced(2, Arc::new(SystemClock::default()), naps, &|name, work| spawned(&name, work).map(drop))?;
    let build = stalled_write(&rig.files.inner.faults, ".lex");
    let begun = Arc::clone(&build);
    rig.files.arm(
        "MANIFEST-",
        0,
        Box::new(move || {
            until(|| begun.met());
            Err(Failure::Refused { path: "disk".into(), reason: "it is full".to_owned() })
        }),
    );
    let planned = Plan { rooms: ROOMS, ..plan(2, EVERY) };
    let failed = sync(&pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), planned);
    let faults = &rig.files.inner.faults;
    rig.collection.files().clear()?;
    let during = leavings(&rig.collection, faults);
    build.end();
    pool.close()?;
    assert_eq!((failed.is_err(), during.is_empty()), (true, false));
    rig.collection.files().clear()?;
    assert_eq!(leavings(&rig.collection, faults), Vec::<PathBuf>::new());
    Ok(())
}

#[test]
fn a_fold_keeps_the_files_it_writes_though_the_store_is_cleared_beside_it() -> Tested {
    let rig = Rig::new()?;
    (0..4).for_each(|number| rig.tree.put(&format!("notes/{number}.txt"), &format!("ferry {number}")));
    rig.sync(2)?;
    let ids: Vec<u64> = rig.collection.snapshot().parts().iter().map(|part| part.opened.id).collect();
    assert_eq!(ids.len(), 2);
    let clearing = Arc::clone(&rig.collection);
    rig.files.arm(".lex", 0, Box::new(move || clearing.files().clear()));
    assert!(folded(&rig.collection, &Fold::Merge(ids), &|_| false)?);
    rig.collection.files().clear()?;
    assert_eq!(leavings(&rig.collection, &rig.files.inner.faults), Vec::<PathBuf>::new());
    assert_eq!(rig.sync(2)?.unchanged, 4);
    Ok(())
}
