use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_agent::devices::{DeviceReader, DriverReader, SystemMemory};
use sift_agent::known::{CardsRead, DeviceRead, SampleTaken};
use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_plan::hosting::DevicePlace;
use sift_start::Prober;
use sift_testkit::clock::Counting;

use crate::rig::DRIVER;

const ONE_CARD: &[&str] = &["0, 8192, 4096, 610.5, Example Card"];
const MEMORY: SystemMemory = SystemMemory { total: 1_000, free: 400 };
const MINUTE: u64 = 60_000_000_000;

#[derive(Clone, Copy)]
enum Answer {
    Lists,
    Fails,
    Rambles,
    Junk,
    Nothing,
    Hangs,
    Grumbles,
    Repeats,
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
        Answer::Grumbles => "@echo.\r\n@echo no devices were found here\r\n@exit /b 9\r\n".to_owned(),
        Answer::Nothing => "@exit /b 0\r\n".to_owned(),
        Answer::Repeats => "@echo 0, 8192, 4096, 610.5, %*\r\n".to_owned(),
        Answer::Hangs => "@:again\r\n@goto again\r\n".to_owned(),
        Answer::Rambles => "@for /l %%i in (1,1,2000) do @echo 0, 1, 1, wwwwwwwwwwwwwwww\r\n".to_owned(),
    }
}

#[cfg(unix)]
fn script(answer: Answer) -> String {
    let body = match answer {
        Answer::Lists => format!("echo '{}'", ONE_CARD.concat()),
        Answer::Fails => "exit 3".to_owned(),
        Answer::Junk => "echo 'no devices were found here'".to_owned(),
        Answer::Grumbles => "echo; echo 'no devices were found here'; exit 9".to_owned(),
        Answer::Nothing => "exit 0".to_owned(),
        Answer::Repeats => "echo \"0, 8192, 4096, 610.5, $*\"".to_owned(),
        Answer::Hangs => "while :; do :; done".to_owned(),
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

#[derive(Default)]
struct Hurried {
    nanos: AtomicU64,
    each: AtomicU64,
}

impl Clock for Hurried {
    fn now(&self) -> Moment {
        Moment::at(self.nanos.fetch_add(self.each.load(Ordering::SeqCst), Ordering::SeqCst))
    }

    fn rest(&self, _span: Duration) {}
}

fn reader(program: PathBuf) -> DriverReader {
    reader_by(program, Arc::new(Counting::default()))
}

fn reader_by(program: PathBuf, clock: Arc<dyn Clock>) -> DriverReader {
    let drivers = vec![Prober { program, hosted: false }];
    DriverReader::new(drivers, Box::new(|| Some(MEMORY)), clock)
}

fn processor() -> DeviceRead {
    let SystemMemory { total, free } = MEMORY;
    DeviceRead { place: DevicePlace::Processor, name: "the processor".to_owned(), driver: String::new(), total, free }
}

fn card() -> DeviceRead {
    let name = "Example Card".to_owned();
    DeviceRead { place: DevicePlace::Card(0), name, driver: DRIVER.to_owned(), total: 8_192 << 20, free: 4_096 << 20 }
}

#[test]
fn the_driver_is_asked_for_what_a_card_is_read_from_in_the_order_it_is_read() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let program = folder.path().join(PROGRAM);
    write_program(&program, Answer::Repeats)?;
    let devices = reader(program).read().devices;
    let asked: Vec<String> = devices.iter().map(|device| device.name.replace('"', "")).collect();
    let fields = "--query-gpu=index,memory.total,memory.free,driver_version,name --format=csv,noheader,nounits";
    assert_eq!(asked, [fields, "the processor"]);
    Ok(())
}

fn assert_cards_kept_after(answer: Answer) -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let program = folder.path().join(PROGRAM);
    write_program(&program, Answer::Lists)?;
    let mut reader = reader(program.clone());
    assert_eq!(reader.read().devices, [card(), processor()]);
    write_program(&program, answer)?;
    assert_eq!(reader.read().devices, [card(), processor()]);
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
fn the_first_reading_gives_the_processor_without_asking_the_driver() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let program = folder.path().join(PROGRAM);
    write_program(&program, Answer::Lists)?;
    let mut reader = reader(program);
    let first = reader.first();
    assert_eq!(
        (first.devices, first.cards, first.processor),
        (vec![processor()], CardsRead::Awaited, SampleTaken::Missed)
    );
    assert_eq!(reader.read().devices, [card(), processor()]);
    Ok(())
}

#[test]
fn a_driver_that_is_not_there_means_no_cards() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    assert_eq!(reader(folder.path().join("no-driver")).read().devices, [processor()]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_driver_that_can_no_longer_be_started_keeps_the_cards_it_listed() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let program = folder.path().join(PROGRAM);
    write_program(&program, Answer::Lists)?;
    let mut reader = reader(program.clone());
    assert_eq!(reader.read().devices, [card(), processor()]);
    fs::remove_file(&program)?;
    let missed = reader.read();
    assert_eq!((missed.devices, missed.cards), (vec![card(), processor()], CardsRead::Missed));
    let why = "the program of the graphics driver is gone".to_owned();
    assert_eq!(reader.read().cards, CardsRead::Unanswered { why });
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
    assert_eq!(reader.read().devices, [card(), processor()]);
    write_program(&program, Answer::Nothing)?;
    assert_eq!(reader.read().devices, [processor()]);
    Ok(())
}

fn read_by(answers: &[Answer]) -> io::Result<Vec<CardsRead>> {
    let folder = tempfile::tempdir()?;
    let program = folder.path().join(PROGRAM);
    let clock = Arc::new(Hurried::default());
    let mut reader = reader_by(program.clone(), Arc::<Hurried>::clone(&clock));
    let mut read = |answer: &Answer| -> io::Result<CardsRead> {
        write_program(&program, *answer)?;
        clock.each.store(if matches!(answer, Answer::Hangs) { MINUTE } else { 0 }, Ordering::SeqCst);
        Ok(reader.read().cards)
    };
    answers.iter().map(&mut read).collect()
}

#[test]
fn the_cards_are_read_at_once_where_the_driver_lists_them_says_there_is_none_or_is_not_there() -> io::Result<()> {
    assert_eq!(read_by(&[Answer::Lists])?, [CardsRead::Done]);
    assert_eq!(read_by(&[Answer::Nothing])?, [CardsRead::Done]);
    let mut absent = reader(tempfile::tempdir()?.path().join("no-driver"));
    assert_eq!(absent.read().cards, CardsRead::Done);
    Ok(())
}

#[test]
fn a_driver_that_does_not_name_its_cards_twice_in_a_row_is_given_up_with_what_it_said() -> io::Result<()> {
    let given_up = |why: &str| [CardsRead::Awaited, CardsRead::Unanswered { why: why.to_owned() }];
    assert_eq!(read_by(&[Answer::Hangs; 2])?, given_up("the graphics driver did not answer in time"));
    assert_eq!(read_by(&[Answer::Fails; 2])?, given_up("the graphics driver failed with the code 3"));
    let junk = "the graphics driver failed: no devices were found here";
    assert_eq!(read_by(&[Answer::Junk; 2])?, given_up(junk));
    assert_eq!(read_by(&[Answer::Grumbles; 2])?, given_up(junk));
    assert_eq!(read_by(&[Answer::Rambles; 2])?, given_up("the graphics driver said more than sift reads of it"));
    assert_eq!(read_by(&[Answer::Fails, Answer::Hangs])?, given_up("the graphics driver did not answer in time"));
    Ok(())
}

#[test]
fn a_driver_that_misses_an_answer_leaves_the_cards_unread_for_that_time_and_is_given_up_at_the_second() -> io::Result<()>
{
    let given_up = |why: &str| CardsRead::Unanswered { why: why.to_owned() };
    let late = "the graphics driver did not answer in time";
    let read = read_by(&[Answer::Lists, Answer::Hangs, Answer::Lists, Answer::Fails, Answer::Hangs, Answer::Fails])?;
    let missed = [CardsRead::Done, CardsRead::Missed, CardsRead::Done, CardsRead::Missed];
    assert_eq!(
        read,
        [missed.as_slice(), &[given_up(late), given_up("the graphics driver failed with the code 3")]].concat()
    );
    let back = read_by(&[Answer::Hangs, Answer::Hangs, Answer::Lists, Answer::Hangs])?;
    assert_eq!(back, [CardsRead::Awaited, given_up(late), CardsRead::Done, CardsRead::Missed]);
    assert_eq!(read_by(&[Answer::Fails, Answer::Lists])?, [CardsRead::Awaited, CardsRead::Done]);
    Ok(())
}

#[test]
fn a_reading_of_the_processors_memory_that_failed_is_no_sample_and_after_two_it_counts_as_never_read() -> io::Result<()>
{
    let folder = tempfile::tempdir()?;
    let answers = Arc::new(Mutex::new(vec![true, true, false, false, true, false]));
    let left = Arc::clone(&answers);
    let memory = move || locked(&left).pop().unwrap_or(false).then_some(MEMORY);
    let drivers = vec![Prober { program: folder.path().join("no-driver"), hosted: false }];
    let mut reader = DriverReader::new(drivers, Box::new(memory), Arc::new(Hurried::default()));
    let (mut taken, mut said) = (Vec::new(), Vec::new());
    for _ in 0..7 {
        let read = reader.read();
        taken.extend(read.devices.iter().map(|device| device.free));
        said.push(read.processor);
    }
    let (fresh, missed) = (SampleTaken::Fresh, SampleTaken::Missed);
    assert_eq!(said, [fresh, fresh, missed, SampleTaken::Unread, fresh, fresh, missed]);
    let unread = u64::MAX >> 1;
    assert_eq!(taken, [unread, MEMORY.free, MEMORY.free, unread, MEMORY.free, MEMORY.free, MEMORY.free]);
    Ok(())
}
