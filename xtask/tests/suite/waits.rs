use std::io::{ErrorKind, PipeWriter, Read};
use std::process::{Command, Stdio};
use std::time::Duration;

use xtask::processes::{USUAL, allowance, guarded, ran};
use xtask::steps::{BAR, STEPS, Step};
use xtask::waits::{Ending, answered, end, ended, fault, fed, waited};

use crate::{Tested, fail, failure, heard};

const LONG: Duration = Duration::from_mins(5);
const WAITING_BELOW: &str = "alias.below=!git hash-object --stdin";

fn waiting() -> Result<(Command, PipeWriter), std::io::Error> {
    let (reader, writer) = std::io::pipe()?;
    let mut command = crate::git(&std::env::temp_dir());
    command.args(["-c", WAITING_BELOW, "below"]).stdin(Stdio::from(reader));
    Ok((command, writer))
}

#[test]
fn a_program_that_ends_in_its_time_gives_its_status_and_what_it_said() -> Tested {
    let mut version = xtask::children::program("cargo");
    assert!(ended(version.arg("--version").stdout(Stdio::null()), LONG)?.success());
    let said = answered(&mut version, LONG)?;
    assert!(said.status.success());
    assert!(said.stdout.starts_with(b"cargo "));
    let refused = answered(xtask::children::program("cargo").arg("no-such-subcommand-for-the-gate"), LONG)?;
    assert!(!refused.status.success() && !refused.stderr.is_empty());
    Ok(())
}

#[test]
fn a_program_that_is_answered_reads_nothing_from_the_terminal() -> Tested {
    let (mut command, open) = waiting()?;
    let empty = answered(&mut command, LONG)?;
    assert_eq!(String::from_utf8_lossy(&empty.stdout).trim(), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
    drop(open);
    Ok(())
}

#[test]
fn a_program_reads_to_its_end_what_it_is_handed() -> Tested {
    let mut stripped = crate::git(std::path::Path::new("."));
    stripped.arg("stripspace");
    let long = "a line\n".repeat(50_000);
    assert_eq!(String::from_utf8(fed(&mut stripped, long.clone().into_bytes(), LONG)?.stdout)?, long);
    Ok(())
}

#[test]
fn a_program_that_goes_past_its_limit_is_ended_with_all_it_started_and_named_with_the_limit() -> Tested {
    let (mut command, open) = waiting()?;
    let (mut heard, told) = std::io::pipe()?;
    let over = ended(command.stdout(told), Duration::from_millis(100));
    assert_eq!(over.as_ref().err().map(std::io::Error::kind), Some(ErrorKind::TimedOut));
    assert_eq!(failure(over), "git did not end within 100ms and was ended");
    drop(command);
    let mut rest = Vec::new();
    heard.read_to_end(&mut rest)?;
    assert_eq!(rest, b"");
    drop(open);
    Ok(())
}

#[test]
fn a_program_that_cannot_be_ended_is_named_by_its_process() -> Tested {
    let (mut command, open) = waiting()?;
    let told = std::cell::Cell::new(0);
    let spared = |process| {
        told.set(process);
        true
    };
    let ending = Ending { limit: Duration::from_millis(100), grace: Duration::ZERO, end: &spared };
    let over = waited(&mut command, &ending);
    let process = told.get();
    assert_ne!(process, 0);
    let said = format!(
        "git did not end within 100ms and could not be ended, or a program it started still holds its output: end \
         the process {process} and what it started by hand"
    );
    assert_eq!(failure(over), said);
    assert!(end(process));
    drop(open);
    Ok(())
}

#[test]
fn a_fault_of_a_program_says_whether_it_did_not_start_or_did_not_end() {
    let absent = answered(&mut Command::new("no-such-program-for-the-gate"), LONG);
    let why = failure(Command::new("no-such-program-for-the-gate").status());
    let said = absent.err().map(|error| fault("the example", &error));
    assert_eq!(said, Some(format!("the example did not start: {why}")));
    let over = std::io::Error::new(ErrorKind::TimedOut, "git did not end within 1s and was ended");
    assert_eq!(fault("the example", &over), "git did not end within 1s and was ended");
}

#[test]
fn a_command_of_a_step_that_hangs_is_ended_and_fails_the_step_with_the_reason() -> Tested {
    let folder = tempfile::tempdir()?;
    let limit = Duration::from_millis(100);
    let said = fail(&["git did not end within 100ms and was ended"]);
    let (mut command, open) = waiting()?;
    assert_eq!(heard(|say| ran(&mut command, folder.path(), limit, say)), said);
    drop(open);
    let (mut tests, held) = waiting()?;
    assert_eq!(heard(|say| guarded(&mut tests, folder.path(), limit, say)), said);
    drop(held);
    Ok(())
}

#[test]
fn a_step_that_builds_has_longer_than_the_others_to_end() {
    let minutes = |steps: &[Step]| -> Vec<String> {
        let longer = steps.iter().filter(|step| step.limit() != USUAL);
        longer.map(|step| format!("{} {:?}", step.name, step.limit())).collect()
    };
    assert_eq!(USUAL, Duration::from_mins(10));
    assert_eq!(minutes(STEPS), ["lint 1800s", "tests 3600s", "packaged 1800s"]);
    assert_eq!(minutes(BAR), ["ratchet-lint 1800s", "ratchet-tests 3600s"]);
    assert_eq!(allowance("no step of the gate"), USUAL);
}

#[test]
fn the_gate_waits_for_a_program_in_one_module_only() -> Tested {
    let waiting = [".status()", ".output()", ".spawn()", ".wait()", ".wait_with_output()"];
    let mut named = Vec::new();
    for path in xtask::files::walked(crate::real_root(), "xtask/src")? {
        let text = std::fs::read_to_string(crate::real_root().join(&path))?;
        named.extend(waiting.iter().any(|call| text.contains(call)).then_some(path));
    }
    assert_eq!(named, ["xtask/src/waits.rs"]);
    Ok(())
}
