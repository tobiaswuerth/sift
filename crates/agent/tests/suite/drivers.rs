use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use sift_agent::devices::{DeviceReader, DriverReader, SystemMemory};
use sift_agent::known::DeviceRead;
use sift_core::time::Clock;
use sift_plan::hosting::DevicePlace;
use sift_start::Prober;
use sift_testkit::clock::Counting;

const ONE_CARD: &[&str] = &["0, 8192, 4096, Example Card"];
const MEMORY: SystemMemory = SystemMemory { total: 1_000, free: 400 };

#[derive(Clone, Copy)]
enum Answer {
    Lists,
    Fails,
    Rambles,
    Junk,
    Nothing,
}

#[cfg(windows)]
const PROGRAM: &str = "driver.cmd";

#[cfg(unix)]
const PROGRAM: &str = "driver";

#[cfg(windows)]
fn script(answer: Answer) -> String {
    match answer {
        Answer::Lists => format!("@echo {}\r\n", ONE_CARD.concat()),
        Answer::Fails => "@exit /b 3\r\n".to_owned(),
        Answer::Junk => "@echo no devices were found here\r\n".to_owned(),
        Answer::Nothing => "@exit /b 0\r\n".to_owned(),
        Answer::Rambles => "@for /l %%i in (1,1,2000) do @echo 0, 1, 1, wwwwwwwwwwwwwwww\r\n".to_owned(),
    }
}

#[cfg(unix)]
fn script(answer: Answer) -> String {
    let body = match answer {
        Answer::Lists => format!("echo '{}'", ONE_CARD.concat()),
        Answer::Fails => "exit 3".to_owned(),
        Answer::Junk => "echo 'no devices were found here'".to_owned(),
        Answer::Nothing => "exit 0".to_owned(),
        Answer::Rambles => {
            "i=0; while [ $i -lt 2000 ]; do echo '0, 1, 1, wwwwwwwwwwwwwwww'; i=$((i+1)); done".to_owned()
        }
    };
    format!("#!/bin/sh\n{body}\n")
}

#[cfg(windows)]
fn write_program(path: &PathBuf, answer: Answer) -> io::Result<()> {
    fs::write(path, script(answer))
}

#[cfg(unix)]
fn write_program(path: &PathBuf, answer: Answer) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, script(answer))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

fn reader(program: PathBuf) -> DriverReader {
    let clock: Arc<dyn Clock> = Arc::new(Counting::default());
    let drivers = vec![Prober { program, hosted: false }];
    DriverReader::new(drivers, Box::new(|| Some(MEMORY)), clock)
}

fn processor() -> DeviceRead {
    let SystemMemory { total, free } = MEMORY;
    DeviceRead { place: DevicePlace::Processor, name: "the processor".to_owned(), total, free }
}

fn card() -> DeviceRead {
    let name = "Example Card".to_owned();
    DeviceRead { place: DevicePlace::Card(0), name, total: 8_192 << 20, free: 4_096 << 20 }
}

fn assert_cards_kept_after(answer: Answer) -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let program = folder.path().join(PROGRAM);
    write_program(&program, Answer::Lists)?;
    let mut reader = reader(program.clone());
    assert_eq!(reader.read(), [card(), processor()]);
    write_program(&program, answer)?;
    assert_eq!(reader.read(), [card(), processor()]);
    Ok(())
}

#[test]
fn a_driver_that_ends_with_a_failure_leaves_the_cards_as_last_read() -> io::Result<()> {
    assert_cards_kept_after(Answer::Fails)
}

#[test]
fn a_driver_that_says_too_much_leaves_the_cards_as_last_read() -> io::Result<()> {
    assert_cards_kept_after(Answer::Rambles)
}

#[test]
fn a_driver_that_is_not_there_means_no_cards() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    assert_eq!(reader(folder.path().join("no-driver")).read(), [processor()]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_driver_that_can_no_longer_be_started_keeps_the_cards_it_listed() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let program = folder.path().join(PROGRAM);
    write_program(&program, Answer::Lists)?;
    let mut reader = reader(program.clone());
    assert_eq!(reader.read(), [card(), processor()]);
    fs::remove_file(&program)?;
    assert_eq!(reader.read(), [card(), processor()]);
    Ok(())
}

#[test]
fn a_driver_that_ends_well_with_nothing_readable_leaves_the_cards_as_last_read() -> io::Result<()> {
    assert_cards_kept_after(Answer::Junk)
}

#[test]
fn a_driver_that_ends_well_and_says_nothing_lists_no_cards() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let program = folder.path().join(PROGRAM);
    write_program(&program, Answer::Lists)?;
    let mut reader = reader(program.clone());
    assert_eq!(reader.read(), [card(), processor()]);
    write_program(&program, Answer::Nothing)?;
    assert_eq!(reader.read(), [processor()]);
    Ok(())
}
