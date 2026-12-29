use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_model::rechecks::{RECHECK_AFTER, Rechecking};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::memory::{fail_a_read, refuse_a_removal};

use crate::parts::{ALL, GPU_GRAPH, Tested};
use crate::shelf::{NOW, Shelf, Unkept, names_kept, only_record, text_of};

type Altered = Vec<(String, String)>;

fn rechecked(shelf: &Shelf, most: Duration) -> Result<Altered, Failure> {
    let mut altered = Vec::new();
    let pace = || Deadline::within(shelf.rig.clock.as_ref(), most);
    let rechecking = Rechecking { files: &shelf.rig.memory, records: &shelf.records, pace: &pace };
    rechecking.run(&mut |one| altered.push((one.folder.display().to_string(), one.why)))?;
    Ok(altered)
}

fn checked_a_day_ago() -> Result<(Shelf, std::path::PathBuf), Box<dyn std::error::Error>> {
    let (shelf, folder) = Shelf::holding("shelf")?;
    shelf.check(&folder)?;
    shelf.rig.clock.advance(RECHECK_AFTER);
    Ok((shelf, folder))
}

const PATIENCE: Duration = Duration::from_secs(30);

fn name(folder: &Path) -> String {
    folder.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[test]
fn a_file_altered_with_the_same_length_and_time_is_found_and_the_next_load_refuses_the_package() -> Tested {
    let (shelf, folder) = checked_a_day_ago()?;
    shelf.rig.memory.faults.damage(&folder.join(GPU_GRAPH), 3);
    assert_eq!(shelf.check(&folder), Ok(()));
    let altered = rechecked(&shelf, PATIENCE)?;
    let [(told, why)] = altered.as_slice() else { return Err(format!("{altered:?}").into()) };
    assert_eq!(*told, folder.display().to_string());
    assert!(why.starts_with(&format!("the package folder is named {} but its contents", name(&folder))), "{why}");
    assert!(matches!(shelf.check(&folder), Err(Unfit::Altered { .. })));
    assert_eq!(rechecked(&shelf, PATIENCE)?, []);
    Ok(())
}

fn pieces_read(shelf: &Shelf) -> Result<usize, Failure> {
    let pieces = Cell::new(0_usize);
    let pace = || {
        pieces.set(pieces.get().saturating_add(1));
        Deadline::within(shelf.rig.clock.as_ref(), PATIENCE)
    };
    Rechecking { files: &shelf.rig.memory, records: &shelf.records, pace: &pace }.run(&mut |_altered| ())?;
    Ok(pieces.get())
}

#[test]
fn a_package_is_read_again_once_its_last_check_is_a_day_old_and_its_record_then_says_the_same() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    shelf.check(&folder)?;
    let record = only_record(&shelf)?;
    let before = text_of(&shelf, &record)?;
    shelf.date(&record, NOW);
    shelf.rig.clock.advance(RECHECK_AFTER.saturating_sub(Duration::from_nanos(1)));
    assert_eq!(pieces_read(&shelf)?, 1, "a look at the records alone");
    shelf.rig.clock.advance(Duration::from_nanos(1));
    assert_eq!(pieces_read(&shelf)?, 1 + ALL.len());
    assert_eq!((only_record(&shelf)?, text_of(&shelf, &record)?), (record, before));
    assert_eq!(shelf.check(&folder), Ok(()));
    Ok(())
}

#[test]
fn a_check_that_is_cut_off_leaves_the_record_as_it_was() -> Tested {
    let (shelf, folder) = checked_a_day_ago()?;
    let before = text_of(&shelf, &only_record(&shelf)?)?;
    let late = Failure::Late(folder.join(GPU_GRAPH));
    fail_a_read(&shelf.rig.memory.faults, GPU_GRAPH, late.clone());
    assert_eq!(rechecked(&shelf, PATIENCE), Err(late));
    assert_eq!(text_of(&shelf, &only_record(&shelf)?)?, before);
    assert_eq!(*locked(&shelf.told), []);
    Ok(())
}

#[test]
fn a_package_that_is_gone_takes_its_record_with_it_and_one_that_cannot_be_read_is_told_and_kept() -> Tested {
    let (shelf, folder) = checked_a_day_ago()?;
    let record = only_record(&shelf)?;
    let denied = Failure::Denied(folder.join(GPU_GRAPH));
    fail_a_read(&shelf.rig.memory.faults, GPU_GRAPH, denied.clone());
    assert_eq!(rechecked(&shelf, PATIENCE)?, []);
    assert_eq!(*locked(&shelf.told), [Unkept { package: record, failure: denied }]);
    shelf.rig.memory.remove(&folder.join(GPU_GRAPH))?;
    assert_eq!(rechecked(&shelf, PATIENCE)?, []);
    assert_eq!(names_kept(&shelf)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn an_altered_package_whose_record_cannot_be_removed_is_told_as_still_trusted() -> Tested {
    let (shelf, folder) = checked_a_day_ago()?;
    shelf.rig.memory.faults.damage(&folder.join(GPU_GRAPH), 3);
    let record = only_record(&shelf)?;
    let denied = Failure::Denied(record.clone());
    refuse_a_removal(&shelf.rig.memory.faults, &name(&record), denied.clone());
    let altered = rechecked(&shelf, PATIENCE)?;
    let ends = format!(", and the record of its last check could not be removed, so a load still trusts it: {denied}");
    assert!(altered.iter().all(|(_, why)| why.ends_with(&ends)) && altered.len() == 1, "{altered:?}");
    assert_eq!(shelf.check(&folder), Ok(()));
    Ok(())
}

#[test]
fn a_record_that_goes_while_the_records_are_read_is_passed_over() -> Tested {
    let (shelf, folder) = checked_a_day_ago()?;
    let record = only_record(&shelf)?;
    fail_a_read(&shelf.rig.memory.faults, &name(&record), Failure::Missing(record.clone()));
    shelf.rig.memory.faults.damage(&folder.join(GPU_GRAPH), 3);
    assert_eq!(rechecked(&shelf, PATIENCE)?, []);
    assert_eq!(*locked(&shelf.told), []);
    assert_eq!(rechecked(&shelf, PATIENCE)?.len(), 1);
    Ok(())
}
