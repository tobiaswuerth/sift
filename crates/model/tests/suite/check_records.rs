use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_model::checks::MOST_CHECK_RECORDS;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::memory::refuse_a_read;
use sift_testkit::seeded::Seeded;

use crate::parts::{CPU_WEIGHTS, FORMULA, GPU_GRAPH, REFERENCE, Tested, formula};
use crate::shelf::{
    Kneading, LONG_AGO, NOW, Shelf, Unkept, assert_reads_the_record_alone, assert_reads_whole, names_kept, only_record,
    place_of, text_of,
};
use crate::writers::{DraftsLeft, Taken};

#[test]
fn a_damaged_record_is_not_believed_and_is_written_anew() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    shelf.check(&folder)?;
    let record = only_record(&shelf)?;
    let whole = text_of(&shelf, &record)?;
    for at in 0..whole.len() {
        shelf.rig.memory.faults.damage(&record, at);
        assert_reads_whole(&shelf, &folder, &format!("byte {at}"))?;
        assert_eq!(text_of(&shelf, &record)?, whole);
    }
    for torn in ["", whole.get(..whole.len().div_euclid(2)).unwrap_or_default(), &format!("{whole}{whole}")] {
        shelf.rig.put(&record, torn.as_bytes())?;
        assert_reads_whole(&shelf, &folder, torn)?;
        assert_eq!(text_of(&shelf, &record)?, whole);
    }
    Ok(())
}

#[test]
fn hostile_check_records_are_never_believed() -> Tested {
    let mut seeded = Seeded::new(258);
    let (shelf, folder) = Shelf::holding("shelf")?;
    shelf.check(&folder)?;
    let record = only_record(&shelf)?;
    let whole = text_of(&shelf, &record)?;
    let other = shelf.records.folder.join(format!("{}.check", "b".repeat(64)));
    shelf.rig.memory.faults.damage(&folder.join(GPU_GRAPH), 3);
    shelf.date(&folder.join(GPU_GRAPH), LONG_AGO.saturating_mul(2));
    for round in 0..200 {
        let mut drawn = whole.clone().into_bytes();
        for _edit in 0..=seeded.below(4) {
            let at = usize::try_from(seeded.below(wide(drawn.len()).max(1)))?;
            let byte = u8::try_from(seeded.below(256))?;
            drawn.splice(at..at.saturating_add(1).min(drawn.len()), std::iter::repeat_n(byte, 1 + round % 3));
        }
        drawn.truncate(usize::try_from(seeded.below(wide(drawn.len()).saturating_mul(2)))?);
        shelf.rig.put(&record, &drawn)?;
        shelf.rig.put(&other, &drawn)?;
        let refused = shelf.check(&folder);
        assert!(matches!(&refused, Err(Unfit::Altered { .. })), "round {round}: {refused:?}");
    }
    Ok(())
}

#[test]
fn the_record_of_another_package_or_of_another_folder_is_not_believed() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    let copy = shelf.put("copies", &formula())?;
    let other = shelf.put("shelf", &formula().replace("query: ", "asked: "))?;
    assert_eq!((folder.file_name(), folder.parent()), (copy.file_name(), other.parent()));
    shelf.check(&folder)?;
    let first = only_record(&shelf)?;
    let text = text_of(&shelf, &first)?;
    for stranger in [&copy, &other] {
        assert_reads_whole(&shelf, stranger, "a folder without a record")?;
        let kept = names_kept(&shelf)?;
        let own = kept.iter().map(|name| shelf.records.folder.join(name)).find(|path| *path != first);
        let own = own.ok_or("a record of its own")?;
        shelf.rig.put(&own, text.as_bytes())?;
        assert_reads_whole(&shelf, stranger, "with the record of the first in its place")?;
        shelf.rig.memory.remove(&own)?;
    }
    Ok(())
}

#[test]
fn a_kill_at_any_change_leaves_the_record_that_stood_or_the_new_one_whole() -> Tested {
    let mut crashes = 0_u32;
    for change in 0.. {
        let (mut shelf, folder) = Shelf::holding("shelf")?;
        shelf.check(&folder)?;
        let record = only_record(&shelf)?;
        let old = text_of(&shelf, &record)?;
        shelf.date(&folder.join(CPU_WEIGHTS), LONG_AGO.saturating_mul(2));
        let at = shelf.rig.memory.faults.changes().saturating_add(change);
        shelf.rig.memory.faults.crash_at(at);
        assert_eq!(shelf.check(&folder), Ok(()), "the package is whole, whatever becomes of its record");
        let cut = shelf.rig.memory.faults.crashed();
        shelf.rig.memory = shelf.rig.memory.faults.restarted();
        shelf.rig.clock.advance(Duration::from_millis(1));
        let stood = text_of(&shelf, &record)?;
        shelf.check(&folder)?;
        let new = text_of(&shelf, &record)?;
        assert_ne!(old, new);
        assert!(stood == old || stood == new, "torn at {change}: {stood}");
        let drafts = names_kept(&shelf)?.iter().filter(|name| name.contains(".check.")).count();
        assert!(drafts <= 1 && names_kept(&shelf)?.len() == drafts.saturating_add(1), "{:?}", names_kept(&shelf)?);
        if !cut {
            break;
        }
        crashes = crashes.saturating_add(1);
    }
    assert!(crashes >= 3, "only {crashes} changes were cut");
    Ok(())
}

#[test]
fn a_record_that_cannot_be_written_is_told_with_its_package_and_one_that_cannot_be_read_is_replaced_unsaid() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    let changes = shelf.rig.memory.faults.changes();
    shelf.rig.memory.faults.refuse_at(changes);
    assert_eq!(shelf.check(&folder), Ok(()));
    let draft = place_of(&shelf, &folder).with_added_extension(format!("{}.new", NOW.as_nanos()));
    let failure = Failure::Refused { path: draft, reason: "the fake files refused this write".to_owned() };
    assert_eq!(*locked(&shelf.told), [Unkept { package: folder.clone(), failure }]);
    assert_eq!(names_kept(&shelf)?, Vec::<String>::new());
    locked(&shelf.told).clear();
    shelf.check(&folder)?;
    refuse_a_read(&shelf.rig.memory.faults, ".check");
    assert_reads_whole(&shelf, &folder, "an unreadable record")?;
    assert_eq!(*locked(&shelf.told), []);
    assert_reads_the_record_alone(&shelf, &folder)
}

#[test]
fn a_record_that_stands_although_writing_it_failed_is_no_failure() -> Tested {
    for (stands, drafts) in
        [(true, DraftsLeft::Go), (false, DraftsLeft::Go), (true, DraftsLeft::Stay), (false, DraftsLeft::Stay)]
    {
        let (shelf, folder) = Shelf::holding("shelf")?;
        shelf.check(&folder)?;
        let place = place_of(&shelf, &folder);
        let text = if stands { text_of(&shelf, &place)? } else { "another record".to_owned() };
        shelf.rig.memory.remove(&place)?;
        let taken = Taken { inner: &shelf.rig.memory, text, drafts };
        shelf.check_in(&taken, &folder, Some(&shelf.records))?;
        let told = Unkept { package: folder, failure: Failure::Denied(place) };
        assert_eq!(*locked(&shelf.told), if stands { Vec::new() } else { vec![told] }, "stands: {stands}");
        let left = if drafts == DraftsLeft::Go { 1 } else { 2 };
        assert_eq!(names_kept(&shelf)?.len(), left, "{:?}", names_kept(&shelf)?);
    }
    Ok(())
}

#[test]
fn a_new_record_takes_with_it_those_whose_folder_is_gone_or_untold_and_touches_no_other_file() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    let gone = shelf.put("gone", &formula())?;
    let left = |name: &str| shelf.records.folder.join(name);
    let hash = "a".repeat(64);
    let strange = ["notes.txt", "a.check", "check", "a.check.1.new"].map(str::to_owned);
    let near = ["", ".checks", ".check.new", ".check.1.new.old", ".check.one.new", ".check.1.old", ".txt"];
    let kept: Vec<String> = strange.into_iter().chain(near.map(|end| format!("{hash}{end}"))).collect();
    for name in &kept {
        shelf.rig.put(&left(name), b"kept by hand")?;
    }
    let (of_gone, live) = (format!("{}\nrest\n", gone.display()), format!("{}\nrest\n", folder.display()));
    let empty = String::new();
    let ours = [(".check", &live), (".check.7.new", &live), (".check.8.new", &empty)]
        .map(|(end, text)| (format!("{hash}{end}"), text));
    for (name, text) in &ours {
        shelf.rig.put(&left(name), text.as_bytes())?;
    }
    let other = "b".repeat(64);
    for (end, text) in [(".check", ""), (".check.9.new", "\nsecond line"), (".check.10.new", &of_gone)] {
        shelf.rig.put(&left(&format!("{other}{end}")), text.as_bytes())?;
    }
    shelf.rig.memory.erase(&gone)?;
    shelf.rig.put(Path::new(FORMULA), b"a recipe in the folder the worker stands in")?;
    shelf.check(&folder)?;
    let own = place_of(&shelf, &folder).file_name().ok_or("a name")?.to_string_lossy().into_owned();
    let mut wanted: Vec<String> = kept.into_iter().chain(ours.into_iter().map(|(name, _)| name)).chain([own]).collect();
    wanted.sort_unstable();
    assert_eq!(names_kept(&shelf)?, wanted);
    Ok(())
}

#[test]
fn a_neighbour_that_cannot_be_read_or_is_gone_by_then_keeps_no_record_from_being_written() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    let beside = ["a", "b", "c"].map(|sign| shelf.records.folder.join(format!("{}.check", sign.repeat(64))));
    for place in &beside {
        shelf.rig.put(place, format!("{}\n", folder.display()).as_bytes())?;
    }
    let [unreadable, met, vanishing] = &beside;
    let vanish = |path: &Path| {
        if path == met {
            assert!(matches!(shelf.rig.memory.erase(vanishing), Ok(())), "the fake files keep it");
        }
    };
    refuse_a_read(&shelf.rig.memory.faults, &unreadable.to_string_lossy());
    shelf.check_in(&Kneading::on_read(&shelf.rig.memory, &vanish), &folder, Some(&shelf.records))?;
    assert_eq!(*locked(&shelf.told), []);
    let mut wanted = [unreadable.clone(), met.clone(), place_of(&shelf, &folder)];
    wanted.sort_unstable();
    let kept: Vec<PathBuf> = names_kept(&shelf)?.iter().map(|name| shelf.records.folder.join(name)).collect();
    assert_eq!(kept, wanted);
    assert_reads_the_record_alone_of(&shelf, &folder)
}

fn assert_reads_the_record_alone_of(shelf: &Shelf, folder: &Path) -> Tested {
    let record = shelf.rig.memory.length(&place_of(shelf, folder))?;
    let unchecked = shelf.unchecked(folder)?;
    assert_eq!(shelf.read_by(|| shelf.check(folder))?, unchecked.saturating_add(record));
    Ok(())
}

#[test]
fn at_most_sixty_four_records_are_kept_and_the_one_written_longest_ago_goes_first() -> Tested {
    assert_eq!(MOST_CHECK_RECORDS, 64);
    let shelf = Shelf::new()?;
    let named = |place: PathBuf| place.file_name().map(|name| name.to_string_lossy().into_owned()).ok_or("a name");
    let (mut places, mut folders) = (Vec::new(), Vec::new());
    for number in 0..67_u64 {
        let folder = shelf.put(&format!("shelf-{number}"), &formula())?;
        shelf.check(&folder)?;
        let place = place_of(&shelf, &folder);
        shelf.date(&place, LONG_AGO.saturating_add(Duration::from_secs(number)));
        places.push(named(place)?);
        folders.push(folder);
        let mut wanted: Vec<String> = places.iter().rev().take(MOST_CHECK_RECORDS).cloned().collect();
        wanted.sort_unstable();
        assert_eq!(names_kept(&shelf)?, wanted, "after {number}");
    }
    let full = names_kept(&shelf)?;
    for folder in folders.iter().rev().take(2) {
        shelf.date(&folder.join(REFERENCE), LONG_AGO.saturating_mul(2));
        assert_reads_whole(&shelf, folder, "a package of another time")?;
        assert_eq!(names_kept(&shelf)?, full, "a record written anew pushed another out");
    }
    Ok(())
}
