use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::{env, thread};

use crate::Tested;
use crate::orphans::{child_arguments, told};

const QUITTER: &str = "quitting::quitting_child";
const QUITS_FLAG: &str = "--quits";
const CODE: u8 = 70;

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
