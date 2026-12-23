use std::env;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use sift_start::spawn;

use crate::Tested;

const STARTER: &str = "orphans::starting_child";
const READER: &str = "sort";
const STARTS_FLAG: &str = "--starts";
const STARTERS: usize = 4;
const OWN_STARTS: usize = 8;
const MOST_STARTS: usize = 64;
const ROUNDS: usize = 5;

pub(crate) fn told(flag: &str) -> bool {
    env::args().any(|argument| argument == flag)
}

pub(crate) fn after(flag: &str) -> Option<String> {
    env::args().find_map(|argument| argument.strip_prefix(flag).map(str::to_owned))
}

pub(crate) fn child_arguments(test: &str, flag: &str) -> Vec<OsString> {
    ["--exact", test, "--", flag].iter().map(OsString::from).collect()
}

#[test]
fn starting_child() {
    if !told(STARTS_FLAG) {
        assert!(!told(STARTS_FLAG));
        return;
    }
    let reader = Path::new(READER);
    for _ in 0..STARTERS {
        let _starting = thread::spawn(move || {
            let held: Vec<_> = (0..MOST_STARTS).map(|_| spawn(reader, &[], None)).collect();
            drop(held);
        });
    }
    let held: Vec<_> = (0..OWN_STARTS).map(|_| spawn(reader, &[], None)).collect();
    assert_eq!(held.iter().filter(|child| child.is_ok()).count(), OWN_STARTS);
}

#[test]
fn every_child_of_a_starter_that_ends_while_it_starts_them_ends_too() -> Tested {
    let program = env::current_exe()?;
    for _ in 0..ROUNDS {
        let mut starter = Command::new(&program)
            .args(child_arguments(STARTER, STARTS_FLAG))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut said = String::new();
        starter.stderr.take().ok_or("the starter's errors are piped")?.read_to_string(&mut said)?;
        assert_eq!(said, "");
        assert!(starter.wait()?.success());
    }
    Ok(())
}
