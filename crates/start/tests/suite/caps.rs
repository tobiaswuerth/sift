use std::env;
use std::ffi::OsString;

use sift_start::{spawn, start};

use crate::Tested;

const CAP: u64 = 64 << 20;
const GIBIBYTE: usize = 1 << 30;
const ALLOCATION_FAILED: i32 = 101;
const ALLOCATION_REFUSED: &str = "the allocation was refused";
const CHILD: &str = "allocating::allocation_child";

fn allocating_arguments() -> Vec<OsString> {
    vec![
        OsString::from("--exact"),
        OsString::from(CHILD),
        OsString::from("--"),
        OsString::from("--allocate"),
        OsString::from(GIBIBYTE.to_string()),
    ]
}

#[test]
fn a_child_under_a_cap_that_allocates_a_gibibyte_fails_instead_of_crashing() -> Tested {
    let program = env::current_exe()?;
    let child = spawn(&program, &allocating_arguments(), Some(CAP))?;
    let output = child.wait_with_output()?;
    let said = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(ALLOCATION_FAILED), "{said}");
    assert!(said.contains(ALLOCATION_REFUSED), "{said}");
    Ok(())
}

#[test]
fn a_child_without_a_cap_that_allocates_a_gibibyte_succeeds() -> Tested {
    let program = env::current_exe()?;
    let output = spawn(&program, &allocating_arguments(), None)?.wait_with_output()?;
    let said = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(said.contains("1 passed"), "{said}");
    Ok(())
}

#[test]
fn a_detached_child_starts_and_runs_to_its_end() -> Tested {
    let program = env::current_exe()?;
    let arguments = [OsString::from("--list")];
    assert_eq!(start(&program, &arguments, None), Ok(()));
    assert_eq!(start(&program, &arguments, Some(CAP)), Ok(()));
    Ok(())
}

#[test]
fn a_cap_of_zero_is_refused_by_the_system() -> Tested {
    if !cfg!(windows) {
        return Ok(());
    }
    let program = env::current_exe()?;
    let refused = start(&program, &[], Some(0)).err().map(|fault| fault.to_string());
    assert_eq!(refused, Some(std::io::Error::from_raw_os_error(87).to_string()));
    Ok(())
}

#[test]
fn a_program_that_cannot_be_started_names_its_refusal() -> Tested {
    let program = env::current_exe()?.with_file_name("definitely-not-a-program-sift-start");
    let missing = std::io::Error::from_raw_os_error(2).to_string();
    let detached = start(&program, &[], None).err().map(|fault| fault.to_string());
    let piped = spawn(&program, &[], None).err().map(|fault| fault.to_string());
    assert_eq!(detached, Some(missing.clone()));
    assert_eq!(piped, Some(missing));
    Ok(())
}

#[test]
fn a_cap_does_not_hide_a_missing_program() -> Tested {
    if !cfg!(windows) {
        return Ok(());
    }
    let program = env::current_exe()?.with_file_name("definitely-not-a-program-sift-start");
    let missing = std::io::Error::from_raw_os_error(2).to_string();
    let detached = start(&program, &[], Some(CAP)).err().map(|fault| fault.to_string());
    let piped = spawn(&program, &[], Some(CAP)).err().map(|fault| fault.to_string());
    assert_eq!(detached, Some(missing.clone()));
    assert_eq!(piped, Some(missing));
    Ok(())
}
