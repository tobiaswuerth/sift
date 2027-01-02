use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use sift_start::{
    AS_THE_DRIVER_LISTS, FloatsTaken, GPU_ORDER, GPU_SHOWN, LibraryPath, NARROW_FLOATS, OnDevice, SEARCH_PATH,
    StartFault, spawn_on,
};

use crate::Tested;
use crate::orphans::{after, child_arguments};

const SHOWN_CHILD: &str = "devices::shown_child";
const SHOWN: &str = "--shown=";
const FOUND: &str = "--found=";
const NARROWED_CHILD: &str = "devices::narrowed_child";
const NARROWED: &str = "--narrowed=";
const PARTING: &str = if cfg!(windows) { ";" } else { ":" };

#[test]
fn shown_child() -> Tested {
    if let Some(wanted) = after(SHOWN) {
        assert_eq!(env::var(GPU_SHOWN)?, wanted);
        assert_eq!(env::var(GPU_ORDER)?, AS_THE_DRIVER_LISTS);
        assert_eq!(env::var(SEARCH_PATH).unwrap_or_default(), after(FOUND).ok_or("the search path wanted")?);
    }
    Ok(())
}

fn sees(device: &OnDevice<'_>, shown: &str, found: &str) -> Result<bool, Box<dyn std::error::Error>> {
    let mut arguments = child_arguments(SHOWN_CHILD, &format!("{SHOWN}{shown}"));
    arguments.push(format!("{FOUND}{found}").into());
    let child = spawn_on(&env::current_exe()?, &arguments, device)?;
    Ok(child.wait_with_output()?.status.success())
}

#[test]
fn a_program_started_on_a_card_is_shown_that_card_alone_and_one_without_a_card_is_shown_none() -> Tested {
    assert_eq!(GPU_SHOWN, "CUDA_VISIBLE_DEVICES");
    let inherited = env::var(SEARCH_PATH).unwrap_or_default();
    let on = |card| OnDevice { sought: None, card, floats: FloatsTaken::Inherited };
    assert_eq!(
        [
            sees(&on(Some(0)), "0", &inherited)?,
            sees(&on(Some(3)), "3", &inherited)?,
            sees(&on(Some(u32::MAX)), "4294967295", &inherited)?,
            sees(&on(None), "-1", &inherited)?,
            sees(&on(None), "0", &inherited)?,
        ],
        [true, true, true, true, false]
    );
    Ok(())
}

#[test]
fn a_program_started_on_a_card_finds_its_libraries_before_whatever_its_starter_would_find() -> Tested {
    let inherited = env::var_os(SEARCH_PATH);
    let sought = Some(LibraryPath { folder: Path::new("the-libraries"), inherited: inherited.as_deref() });
    let rest = inherited.as_deref().map(OsStr::to_string_lossy).filter(|held| !held.is_empty());
    let wanted = rest.map_or_else(|| "the-libraries".to_owned(), |held| format!("the-libraries{PARTING}{held}"));
    assert!(sees(&OnDevice { sought, card: Some(1), floats: FloatsTaken::Inherited }, "1", &wanted)?);
    Ok(())
}

#[test]
fn a_program_is_not_started_on_a_card_with_a_folder_that_no_search_path_can_name() -> Tested {
    let folder = PathBuf::from(format!("two{PARTING}parts"));
    let sought = Some(LibraryPath { folder: &folder, inherited: None });
    let arguments = child_arguments(SHOWN_CHILD, SHOWN);
    let refused =
        spawn_on(&env::current_exe()?, &arguments, &OnDevice { sought, card: None, floats: FloatsTaken::Inherited })
            .err();
    assert_eq!(refused, Some(StartFault::Unsought { folder: folder.clone(), parting: PARTING }));
    Ok(())
}

#[test]
fn narrowed_child() {
    if let Some(wanted) = after(NARROWED) {
        assert_eq!(env::var(NARROW_FLOATS).unwrap_or_default(), wanted);
    }
}

#[test]
fn a_program_for_whole_floats_is_told_so_and_any_other_is_given_what_its_starter_has() -> Tested {
    assert_eq!(NARROW_FLOATS, "NVIDIA_TF32_OVERRIDE");
    let inherited = env::var(NARROW_FLOATS).unwrap_or_default();
    let narrowed = |floats: FloatsTaken, wanted: &str| -> Result<bool, Box<dyn std::error::Error>> {
        let arguments = child_arguments(NARROWED_CHILD, &format!("{NARROWED}{wanted}"));
        let child = spawn_on(&env::current_exe()?, &arguments, &OnDevice { sought: None, card: Some(0), floats })?;
        Ok(child.wait_with_output()?.status.success())
    };
    let (whole, given) = (FloatsTaken::Whole, FloatsTaken::Inherited);
    let seen = [narrowed(whole, "0")?, narrowed(given, &inherited)?, narrowed(whole, "1")?, narrowed(given, "1")?];
    assert_eq!(seen, [true, true, false, inherited == "1"]);
    Ok(())
}
