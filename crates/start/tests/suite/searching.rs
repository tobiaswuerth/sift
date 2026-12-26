use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use sift_core::time::Deadline;
use sift_start::{
    AS_THE_DRIVER_LISTS, Consulting, GPU_ORDER, LibraryPath, SEARCH_PATH, StartFault, consult_beside, spawn,
    spawn_beside,
};
use sift_store::clock::SystemClock;

use crate::Tested;
use crate::orphans::{after, child_arguments};

const SEEKER: &str = "searching::seeking_child";
const SEEKS: &str = "--seeks=";
const PARTING: &str = if cfg!(windows) { ";" } else { ":" };

#[test]
fn seeking_child() -> Tested {
    if let Some(wanted) = after(SEEKS) {
        assert_eq!(env::var(SEARCH_PATH)?, wanted);
        assert_eq!(env::var(GPU_ORDER)?, AS_THE_DRIVER_LISTS);
    }
    Ok(())
}

fn searches(inherited: Option<&OsStr>, wanted: &str) -> Result<bool, Box<dyn std::error::Error>> {
    let beside = LibraryPath { folder: Path::new("the-libraries"), inherited };
    let arguments = child_arguments(SEEKER, &format!("{SEEKS}{wanted}"));
    let child = spawn_beside(&env::current_exe()?, &arguments, beside)?;
    Ok(child.wait_with_output()?.status.success())
}

#[test]
fn a_program_finds_its_libraries_before_whatever_its_starter_would_find() -> Tested {
    let inherited = env::var_os("PATH").ok_or("a search path")?;
    let wanted = format!("the-libraries{PARTING}{}", inherited.to_string_lossy());
    assert_eq!((searches(Some(&inherited), &wanted)?, searches(Some(&inherited), "the-libraries")?), (true, false));
    assert_eq!((searches(None, "the-libraries")?, searches(Some(OsStr::new("")), "the-libraries")?), (true, true));
    Ok(())
}

#[test]
fn a_program_that_is_only_asked_something_finds_its_libraries_too() -> Tested {
    let clock = SystemClock::default();
    let asked = |wanted: &str| {
        let beside = LibraryPath { folder: Path::new("the-libraries"), inherited: None };
        let deadline = Deadline::within(&clock, std::time::Duration::from_secs(5));
        let consulting = Consulting { clock: &clock, deadline, most: 64 << 10 };
        let arguments = child_arguments(SEEKER, &format!("{SEEKS}{wanted}"));
        consult_beside(&env::current_exe()?, &arguments, Some(beside), &consulting).map(|consulted| consulted.code)
    };
    assert_eq!([asked("the-libraries")?, asked("another-folder")?], [Some(0), Some(101)]);
    Ok(())
}

#[test]
fn every_program_that_is_started_counts_the_gpus_as_the_driver_lists_them() -> Tested {
    let inherited = env::var(SEARCH_PATH).unwrap_or_default();
    let arguments = child_arguments(SEEKER, &format!("{SEEKS}{inherited}"));
    let ended = spawn(&env::current_exe()?, &arguments, None)?.wait_with_output()?;
    assert_eq!(ended.status.code(), Some(0), "{}", String::from_utf8_lossy(&ended.stdout));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_folder_with_the_other_mark_at_which_the_loader_parts_its_list_is_refused_too() -> Tested {
    let folder = PathBuf::from("two;parts");
    let beside = LibraryPath { folder: &folder, inherited: None };
    let refused = spawn_beside(&env::current_exe()?, &child_arguments(SEEKER, SEEKS), beside).err();
    assert_eq!(refused, Some(StartFault::Unsought { folder, parting: ";" }));
    Ok(())
}

#[test]
fn a_folder_that_no_search_path_can_name_is_refused_before_anything_starts() -> Tested {
    let folder = PathBuf::from(format!("two{PARTING}parts"));
    let beside = LibraryPath { folder: &folder, inherited: None };
    let refused = spawn_beside(&env::current_exe()?, &child_arguments(SEEKER, SEEKS), beside).err();
    assert_eq!(refused, Some(StartFault::Unsought { folder: folder.clone(), parting: PARTING }));
    let said = StartFault::Unsought { folder, parting: PARTING }.to_string();
    let wanted = format!(
        "the system searches no folder for libraries whose name holds `{PARTING}`, as two{PARTING}parts does: put it \
         elsewhere"
    );
    assert_eq!(said, wanted);
    Ok(())
}
