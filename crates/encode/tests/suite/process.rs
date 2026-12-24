use std::io::{Read, stdin};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use sift_core::held::locked;
use sift_encode::Attended;
use sift_testkit::clock::until;

use crate::Tested;

const CHILD: &str = "process::staying_child";
const STAYS: &str = "SIFT_TEST_CHILD_STAYS";

#[test]
fn staying_child() -> Tested {
    if std::env::var_os(STAYS).is_some() {
        assert_eq!(stdin().read_to_end(&mut Vec::new())?, 0);
    }
    Ok(())
}

fn child() -> Result<Command, Box<dyn std::error::Error>> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["--exact", CHILD]).stdin(Stdio::piped()).stdout(Stdio::null());
    Ok(command)
}

#[test]
fn a_process_that_stays_is_ended_by_the_kill_and_its_end_is_told_only_then() -> Tested {
    let mut staying = child()?.env(STAYS, "1").spawn()?;
    let _held_open = staying.stdin.take();
    let attended: Mutex<Box<dyn Attended>> = Mutex::new(Box::new(staying));
    assert_eq!(locked(&attended).ended()?, None);
    locked(&attended).kill()?;
    until(|| locked(&attended).ended().is_ok_and(|status| status.is_some_and(|status| !status.success())));
    Ok(())
}

#[test]
fn a_process_that_leaves_by_itself_is_told_with_the_code_it_left_with() -> Tested {
    let attended: Mutex<Box<dyn Attended>> = Mutex::new(Box::new(child()?.spawn()?));
    until(|| locked(&attended).ended().is_ok_and(|status| status.is_some()));
    assert_eq!(locked(&attended).ended()?.and_then(|status| status.code()), Some(0));
    Ok(())
}
