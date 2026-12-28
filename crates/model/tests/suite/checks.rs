use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_core::held::locked;
use sift_model::checks::CLEARLY_OLDER;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::memory::bytes_read;
use sift_testkit::seeded::Seeded;

use crate::parts::{ALL, CPU_WEIGHTS, FORMULA, GPU_GRAPH, REFERENCE, Tested, formula, installed, parts};
use crate::reading_folder::Lying;
use crate::shelf::{
    Kneading, LONG_AGO, NOW, Shelf, assert_reads_the_record_alone, assert_reads_whole, listed_bytes, names_kept,
    only_record, place_of, text_of,
};

#[test]
fn a_package_checked_once_is_opened_again_without_a_byte_of_it_read_for_the_check() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    assert_reads_whole(&shelf, &folder, "the first")?;
    assert_reads_the_record_alone(&shelf, &folder)?;
    let mut wanted = vec![folder.display().to_string(), folder.file_name().ok_or("a name")?.to_string_lossy().into()];
    for file in ALL {
        let length = shelf.rig.memory.length(&folder.join(file))?;
        wanted.push(format!("{length} {} {file}", LONG_AGO.as_nanos()));
    }
    let record = only_record(&shelf)?;
    assert_eq!(text_of(&shelf, &record)?, format!("{}\n", wanted.join("\n")));
    assert_eq!(record, place_of(&shelf, &folder));
    assert_eq!(*locked(&shelf.told), []);
    Ok(())
}

#[test]
fn a_file_of_another_time_has_the_package_read_whole_again_and_recorded_anew() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    shelf.check(&folder)?;
    for file in ALL {
        for at in [LONG_AGO.saturating_mul(2), LONG_AGO] {
            shelf.date(&folder.join(file), at);
            assert_reads_whole(&shelf, &folder, file)?;
            assert_reads_the_record_alone(&shelf, &folder)?;
        }
    }
    Ok(())
}

#[test]
fn a_damaged_file_of_another_time_or_length_is_refused_as_without_a_record_and_the_record_can_be_forgotten() -> Tested {
    for longer in [false, true] {
        let (shelf, folder) = Shelf::holding("shelf")?;
        shelf.check(&folder)?;
        let file = folder.join(GPU_GRAPH);
        if longer {
            shelf.rig.put(&file, b"gpu graph and more")?;
            shelf.date(&file, LONG_AGO);
        } else {
            shelf.rig.memory.faults.damage(&file, 3);
            shelf.date(&file, LONG_AGO.saturating_mul(2));
        }
        let plain = shelf.check_in(&shelf.rig.memory, &folder, None);
        assert!(matches!(&plain, Err(Unfit::Altered { .. })), "{plain:?}");
        for _again in 0..2 {
            assert_eq!(shelf.check(&folder), plain, "longer: {longer}");
        }
        for _again in 0..2 {
            shelf.records.forget(&shelf.rig.memory, &folder)?;
            assert_eq!(names_kept(&shelf)?, Vec::<String>::new(), "longer: {longer}");
        }
    }
    Ok(())
}

#[test]
fn a_file_replaced_by_one_of_the_same_length_and_time_is_not_noticed_until_the_record_goes() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    shelf.check(&folder)?;
    shelf.rig.memory.faults.damage(&folder.join(GPU_GRAPH), 3);
    assert_eq!(shelf.check(&folder), Ok(()));
    shelf.rig.memory.remove(&only_record(&shelf)?)?;
    let refused = shelf.check(&folder);
    assert!(matches!(&refused, Err(Unfit::Altered { .. })), "{refused:?}");
    Ok(())
}

#[test]
fn a_file_that_changes_while_the_package_is_read_gets_no_record() -> Tested {
    for file in ALL {
        let (shelf, folder) = Shelf::holding("shelf")?;
        let kneaded = folder.join(file);
        let knead = |path: &Path| {
            if path == kneaded {
                shelf.date(path, LONG_AGO.saturating_mul(2));
            }
        };
        let kneading = Kneading::on_read(&shelf.rig.memory, &knead);
        shelf.check_in(&kneading, &folder, Some(&shelf.records))?;
        assert_eq!(names_kept(&shelf)?, Vec::<String>::new(), "{file}");
        shelf.check_in(&kneading, &folder, Some(&shelf.records))?;
        assert_eq!(names_kept(&shelf)?.len(), 1, "{file}: at rest it is recorded");
    }
    Ok(())
}

#[test]
fn a_file_is_held_against_the_time_the_check_began_however_long_the_reading_took() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    shelf.date(&folder.join(GPU_GRAPH), NOW.saturating_sub(Duration::from_secs(1)));
    let slow = |path: &Path| {
        if path.ends_with(FORMULA) {
            shelf.rig.clock.advance(Duration::from_secs(20));
        }
    };
    shelf.check_in(&Kneading::on_read(&shelf.rig.memory, &slow), &folder, Some(&shelf.records))?;
    assert_eq!(names_kept(&shelf)?, Vec::<String>::new());
    shelf.check(&folder)?;
    assert_reads_the_record_alone(&shelf, &folder)
}

#[test]
fn a_file_whose_time_is_nought_has_none_and_gets_no_record() -> Tested {
    for file in ALL {
        let (shelf, folder) = Shelf::holding("shelf")?;
        shelf.date(&folder.join(file), Duration::ZERO);
        for _again in 0..2 {
            assert_reads_whole(&shelf, &folder, file)?;
            assert_eq!(names_kept(&shelf)?, Vec::<String>::new(), "{file}");
        }
        shelf.date(&folder.join(file), Duration::from_nanos(1));
        shelf.check(&folder)?;
        assert_reads_the_record_alone(&shelf, &folder)?;
    }
    Ok(())
}

#[test]
fn a_file_not_clearly_older_than_the_check_gets_no_record_until_it_is() -> Tested {
    assert_eq!(CLEARLY_OLDER, Duration::from_secs(3));
    let (tick, edge) = (Duration::from_nanos(1), NOW.saturating_sub(CLEARLY_OLDER));
    for file in ALL {
        let (shelf, folder) = Shelf::holding("shelf")?;
        for new in [edge.saturating_add(tick), NOW, NOW.saturating_add(LONG_AGO)] {
            shelf.date(&folder.join(file), new);
            assert_reads_whole(&shelf, &folder, file)?;
            assert_eq!(names_kept(&shelf)?, Vec::<String>::new(), "{file} of {new:?}");
        }
        shelf.date(&folder.join(file), edge);
        shelf.check(&folder)?;
        assert_reads_the_record_alone(&shelf, &folder)?;
        shelf.date(&folder.join(file), NOW);
        for _again in 0..2 {
            assert_reads_whole(&shelf, &folder, file)?;
        }
        shelf.rig.clock.advance(CLEARLY_OLDER);
        shelf.check(&folder)?;
        assert_reads_the_record_alone(&shelf, &folder)?;
    }
    Ok(())
}

#[test]
fn files_that_tell_no_time_are_read_whole_each_time() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    let timeless = Lying { inner: shelf.rig.memory.faults.restarted(), odd: None };
    let least = shelf.unchecked(&folder)?.saturating_add(listed_bytes(&shelf, &folder)?);
    for _again in 0..2 {
        let before = bytes_read(&timeless.inner.faults);
        shelf.check_in(&timeless, &folder, Some(&shelf.records))?;
        let read = bytes_read(&timeless.inner.faults).saturating_sub(before);
        assert!(read >= least, "{read} bytes were read, not {least}");
        assert_eq!(timeless.inner.list(&shelf.records.folder)?, Vec::<String>::new());
    }
    Ok(())
}

#[test]
fn without_a_folder_for_records_or_with_a_part_of_a_path_every_open_reads_the_package_whole() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    let parts = parts(&formula())?;
    let partial = installed(&shelf.rig, &parts)?;
    for file in ALL {
        shelf.date(&partial.join(file), LONG_AGO);
    }
    for (place, records) in [(&folder, None), (&partial, Some(&shelf.records))] {
        let least = shelf.unchecked(place)?.saturating_add(listed_bytes(&shelf, place)?);
        for _again in 0..2 {
            let read = shelf.read_by(|| shelf.check_in(&shelf.rig.memory, place, records))?;
            assert!(read >= least, "{read} bytes were read, not {least}");
        }
        assert_eq!(names_kept(&shelf)?, Vec::<String>::new());
    }
    Ok(())
}

#[test]
fn whatever_happens_to_the_files_a_check_with_records_says_what_one_without_says() -> Tested {
    let mut seeded = Seeded::new(2_580);
    let refusals = Cell::new(0_u32);
    for round in 0..20 {
        let (shelf, folder) = Shelf::holding("shelf")?;
        for step in 0..12_u64 {
            let file = folder.join(ALL.get(usize::try_from(seeded.below(7))?).ok_or("a file")?);
            let at = LONG_AGO.saturating_add(Duration::from_secs(1 + step));
            match seeded.below(4) {
                0 => shelf.date(&file, at),
                1 => shelf.date(&file, NOW),
                2 if !file.ends_with(FORMULA) => {
                    let last = shelf.rig.memory.length(&file)?.saturating_sub(1);
                    shelf.rig.memory.faults.damage(&file, usize::try_from(last)?);
                    shelf.date(&file, at);
                }
                _ => {}
            }
            let plain = shelf.check_in(&shelf.rig.memory, &folder, None);
            refusals.set(refusals.get().saturating_add(u32::from(plain.is_err())));
            assert_eq!(shelf.check(&folder), plain, "round {round}, step {step}");
        }
    }
    assert!((60..200).contains(&refusals.get()), "{} of 240 were refused", refusals.get());
    Ok(())
}

#[test]
fn a_package_whose_listed_file_goes_while_it_is_opened_is_refused_by_its_path() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    let gone = folder.join(REFERENCE);
    let whole = shelf.rig.memory.read(&gone, 0, shelf.rig.memory.length(&gone)?, shelf.rig.deadline())?;
    for records in [None, Some(&shelf.records)] {
        shelf.rig.put(&gone, &whole)?;
        let vanish = |path: &Path| {
            if path.ends_with(CPU_WEIGHTS) {
                assert!(matches!(shelf.rig.memory.erase(&gone), Ok(())), "the fake files keep it");
            }
        };
        let kneading = Kneading::on_read(&shelf.rig.memory, &vanish);
        kneading.stamped.store(true, Ordering::SeqCst);
        let refused = shelf.check_in(&kneading, &folder, records);
        assert_eq!(refused, Err(Unfit::Unreadable(Failure::Missing(gone.clone()))));
    }
    Ok(())
}
