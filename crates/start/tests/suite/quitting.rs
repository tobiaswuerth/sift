use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::{env, thread};

use crate::Tested;
use crate::orphans::{child_arguments, told};

const QUITTER: &str = "quitting::quitting_child";
const QUITS_FLAG: &str = "--quits";
const CODE: u8 = 70;
#[cfg(unix)]
const CROWDED: &str = "quitting::crowded_child";
#[cfg(unix)]
const CROWDED_FLAG: &str = "--crowded";
#[cfg(unix)]
const CROWD: &[&str] = &["CROWD_AHEAD", "CROWD_BEHIND"];
#[cfg(unix)]
const CROWD_BYTES: usize = 100 << 10;
#[cfg(unix)]
const SMALL_STACK_BYTES: usize = 512 << 10;

#[cfg(windows)]
fn quit() -> std::io::Result<()> {
    sift_start::end(None, CODE)
}

#[cfg(unix)]
fn quit() -> std::io::Result<()> {
    sift_start::leave(CODE)
}

#[test]
fn quitting_child() {
    if !told(QUITS_FLAG) {
        assert!(!told(QUITS_FLAG));
        return;
    }
    let stuck: &'static Mutex<()> = Box::leak(Box::default());
    let held = stuck.lock().unwrap_or_else(PoisonError::into_inner);
    let waiting = thread::spawn(|| drop(stuck.lock()));
    assert!(!waiting.is_finished());
    drop(thread::spawn(quit).join());
    drop(held);
}

#[cfg(windows)]
#[test]
fn a_child_is_ended_with_the_code_it_is_given() -> Tested {
    let mut child = Command::new("sort").stdin(Stdio::piped()).stdout(Stdio::null()).spawn()?;
    sift_start::end(Some(&child), CODE)?;
    assert_eq!(child.wait()?.code(), Some(i32::from(CODE)));
    Ok(())
}

#[test]
fn a_program_that_quits_with_a_stuck_thread_ends_with_its_code_and_not_as_a_crash() -> Tested {
    let mut quitter = Command::new(env::current_exe()?);
    let ended = quitter.args(child_arguments(QUITTER, QUITS_FLAG)).stdin(Stdio::null()).output()?;
    assert_eq!(ended.status.code(), Some(i32::from(CODE)), "{ended:?}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn crowded_child() -> Tested {
    if !told(CROWDED_FLAG) {
        assert!(!told(CROWDED_FLAG));
        return Ok(());
    }
    let (process, stack) = (std::process::id().to_string(), format!("--stack={SMALL_STACK_BYTES}:"));
    let lowered = Command::new("prlimit").args(["--pid", &process, &stack]).status();
    let lowered = lowered.map_err(|error| format!("this test needs the program `prlimit` of util-linux: {error}"))?;
    assert!(lowered.success(), "`prlimit` of util-linux did not lower the stack limit: {lowered}");
    let refused = sift_start::leave(CODE).map_err(|error| error.kind());
    assert_eq!(refused, Err(std::io::ErrorKind::ArgumentListTooLong));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_program_that_cannot_quit_since_the_system_refuses_the_shell_is_told_so_and_goes_on() -> Tested {
    let mut crowded = Command::new(env::current_exe()?);
    crowded.args(child_arguments(CROWDED, CROWDED_FLAG)).envs(CROWD.iter().map(|name| (name, "h".repeat(CROWD_BYTES))));
    let ended = crowded.stdin(Stdio::null()).output()?;
    assert!(ended.status.success(), "{}{}", String::from_utf8(ended.stdout)?, String::from_utf8(ended.stderr)?);
    Ok(())
}
