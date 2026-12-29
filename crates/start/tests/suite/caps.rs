use std::env;
use std::ffi::OsString;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
#[cfg(unix)]
use std::process::{Child, Command, Stdio};

use sift_start::{spawn, start};

use crate::Tested;
#[cfg(unix)]
use crate::orphans::{child_arguments, told};

const CAP: u64 = 64 << 20;
const GIBIBYTE: usize = 1 << 30;
const ALLOCATION_FAILED: i32 = 101;
const ALLOCATION_REFUSED: &str = "the allocation was refused";
const CHILD: &str = "allocating::allocation_child";
#[cfg(unix)]
const LIMITED: &str = "caps::limited_starter";
#[cfg(unix)]
const LIMITED_FLAG: &str = "--limited";

fn allocating_arguments(bytes: usize) -> Vec<OsString> {
    vec![
        OsString::from("--exact"),
        OsString::from(CHILD),
        OsString::from("--"),
        OsString::from("--allocate"),
        OsString::from(bytes.to_string()),
    ]
}

#[test]
fn a_child_under_a_cap_that_allocates_a_gibibyte_fails_instead_of_crashing() -> Tested {
    let program = env::current_exe()?;
    let child = spawn(&program, &allocating_arguments(GIBIBYTE), Some(CAP))?;
    let output = child.wait_with_output()?;
    let said = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(ALLOCATION_FAILED), "{said}");
    assert!(said.contains(ALLOCATION_REFUSED), "{said}");
    Ok(())
}

#[test]
fn a_child_without_a_cap_that_allocates_a_gibibyte_succeeds() -> Tested {
    let program = env::current_exe()?;
    let output = spawn(&program, &allocating_arguments(GIBIBYTE), None)?.wait_with_output()?;
    let said = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(said.contains("1 passed"), "{said}");
    Ok(())
}

#[test]
fn a_child_does_its_work_under_a_cap_it_fits_and_not_past_it() -> Tested {
    let (program, cap) = (env::current_exe()?, CAP.saturating_mul(8));
    let ended = |bytes| -> Result<Option<i32>, Box<dyn std::error::Error>> {
        Ok(spawn(&program, &allocating_arguments(bytes), Some(cap))?.wait_with_output()?.status.code())
    };
    let whole = usize::try_from(cap)?;
    assert_eq!((ended(whole / 2)?, ended(whole)?), (Some(0), Some(ALLOCATION_FAILED)));
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_child_whose_cap_is_refused_by_the_system_does_not_run_on_without_one() -> Tested {
    let program = env::current_exe()?;
    let [first, later] = ["sift-start-first", "sift-start-later"].map(|name| program.with_file_name(name));
    for mark in [&first, &later] {
        if mark.try_exists()? {
            std::fs::remove_dir(mark)?;
        }
    }
    let marks_once_its_input_ends = |mark: &Path, cap| {
        let arguments = ["/c", "sort", ">nul", "&", "mkdir"].map(OsString::from);
        spawn(Path::new("cmd"), &[arguments.to_vec(), vec![mark.into()]].concat(), cap)
    };
    let reason = marks_once_its_input_ends(&first, Some(0)).err().map(|fault| fault.to_string());
    assert_eq!(reason, Some(std::io::Error::from_raw_os_error(87).to_string()));
    marks_once_its_input_ends(&later, None)?.wait_with_output()?;
    let marked = (first.try_exists()?, later.try_exists()?);
    std::fs::remove_dir(&later)?;
    assert_eq!(marked, (false, true));
    Ok(())
}

#[test]
fn what_is_written_to_a_child_is_read_by_it_and_what_it_says_is_heard() -> Tested {
    let mut child = spawn(Path::new("sort"), &[], None)?;
    child.stdin.take().ok_or("an input")?.write_all(b"slate\namber\n")?;
    let said = String::from_utf8(child.wait_with_output()?.stdout)?;
    assert_eq!(said.lines().collect::<Vec<_>>(), ["amber", "slate"]);
    Ok(())
}

#[cfg(unix)]
fn capped(script: &str, given: &str, cap: u64) -> Result<String, Box<dyn std::error::Error>> {
    let arguments = ["-c", script, "sh", given].map(OsString::from);
    let output = spawn(Path::new("/bin/sh"), &arguments, Some(cap))?.wait_with_output()?;
    Ok(String::from_utf8(output.stdout)?)
}

#[cfg(unix)]
#[test]
fn a_cap_is_rounded_up_to_a_kibibyte_and_hands_each_argument_on_as_it_was_given() -> Tested {
    let told = "ulimit -v; printf '%s' \"$1\"";
    assert_eq!(capped(told, "two  words", CAP)?, "65536\ntwo  words");
    assert_eq!(capped(told, "", CAP + 1)?, "65537\n");
    let vast = spawn(Path::new("/bin/sh"), &[], Some(u64::MAX)).err().map(|fault| fault.to_string());
    assert_eq!(vast.as_deref(), Some("the memory cap is too large"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn limited_starter() -> Tested {
    if !told(LIMITED_FLAG) {
        assert!(!told(LIMITED_FLAG));
        return Ok(());
    }
    assert_eq!(capped("ulimit -v", "", CAP.saturating_mul(1 << 10))?, "4000000\n");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_stricter_limit_that_the_starter_is_under_stays() -> Tested {
    let mut limited = Command::new("/bin/sh");
    limited.args(["-c", "ulimit -v 4000000; exec \"$@\"", "sh"]).arg(env::current_exe()?);
    let ended = limited.args(child_arguments(LIMITED, LIMITED_FLAG)).stdin(Stdio::null()).output()?;
    assert!(ended.status.success(), "{ended:?}");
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

#[test]
fn the_memory_of_the_machine_is_read_as_a_total_and_no_more_free_than_that() -> Tested {
    let memory = sift_start::memory().ok_or("the memory of this machine")?;
    assert!(memory.free > 0 && memory.free <= memory.total, "{memory:?}");
    Ok(())
}
