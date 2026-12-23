use std::env;
use std::ffi::OsString;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use std::process::Child;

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
fn a_cap_of_zero_is_refused_by_the_system() -> Tested {
    if !cfg!(windows) {
        return Ok(());
    }
    let program = env::current_exe()?;
    let refused = spawn(&program, &[], Some(0)).err().map(|fault| fault.to_string());
    assert_eq!(refused, Some(std::io::Error::from_raw_os_error(87).to_string()));
    Ok(())
}

#[test]
fn a_program_that_cannot_be_started_names_its_refusal() -> Tested {
    let program = env::current_exe()?.with_file_name("definitely-not-a-program-sift-start");
    let missing = std::io::Error::from_raw_os_error(2).to_string();
    let detached = start(&program, &[]).err().map(|fault| fault.to_string());
    let piped = spawn(&program, &[], None).err().map(|fault| fault.to_string());
    assert_eq!(detached, Some(missing.clone()));
    assert_eq!(piped, Some(missing));
    Ok(())
}

#[test]
fn a_cap_does_not_hide_a_missing_program() -> Tested {
    let program = env::current_exe()?.with_file_name("definitely-not-a-program-sift-start");
    let missing = std::io::Error::from_raw_os_error(2).to_string();
    let piped = spawn(&program, &[], Some(CAP)).err().map(|fault| fault.to_string());
    assert_eq!(piped, Some(missing));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_cap_does_not_hide_a_file_that_is_no_program() -> Tested {
    let refused = |file: &Path| spawn(file, &[], Some(CAP)).err().map(|fault| fault.to_string());
    let denied = Some(std::io::Error::from(std::io::ErrorKind::PermissionDenied).to_string());
    let program = env::current_exe()?;
    let plain = program.with_extension("plain");
    std::fs::write(&plain, "")?;
    let refusals = [refused(&plain), refused(program.parent().ok_or("a folder")?)];
    std::fs::remove_file(&plain)?;
    assert_eq!(refusals, [denied.clone(), denied]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_program_that_passes_the_look_and_cannot_run_ends_at_once_with_a_failure() -> Tested {
    let program = env::current_exe()?.with_extension("script");
    std::fs::write(&program, "#!/no/such/interpreter\n")?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    let ended = spawn(&program, &[], Some(CAP)).map(Child::wait_with_output);
    std::fs::remove_file(&program)?;
    let output = ended??;
    assert_eq!((output.status.success(), output.stdout), (false, Vec::new()));
    Ok(())
}
