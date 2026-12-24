use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use sift_start::{LibraryPath, SEARCH_PATH, StartFault, spawn_beside};

use crate::Tested;
use crate::orphans::{after, child_arguments};

const SEEKER: &str = "searching::seeking_child";
const SEEKS: &str = "--seeks=";
const PARTING: &str = if cfg!(windows) { ";" } else { ":" };

#[test]
fn seeking_child() -> Tested {
    if let Some(wanted) = after(SEEKS) {
        assert_eq!(env::var(SEARCH_PATH)?, wanted);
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
