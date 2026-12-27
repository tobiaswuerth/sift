use std::io::{self, ErrorKind, Write};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use crate::children;

pub const ANSWER: Duration = Duration::from_mins(10);
pub const BUILD: Duration = Duration::from_hours(1);
pub const DAY: Duration = Duration::from_hours(24);
const GRACE: Duration = Duration::from_secs(10);

const FELLING: &str = "fell() { kill -STOP \"$1\"; for each in $(pgrep -P \"$1\"); do fell \"$each\"; done; \
                       kill -KILL \"$1\"; }; fell \"$0\"";
const ENDER: &str = if cfg!(windows) { "taskkill" } else { "sh" };
const ENDING: &[&str] = if cfg!(windows) { &["/F", "/T", "/PID"] } else { &["-c", FELLING] };

pub struct Ending<'a> {
    pub limit: Duration,
    pub grace: Duration,
    pub end: &'a dyn Fn(u32) -> bool,
}

fn awaited(child: Child) -> Receiver<io::Result<Output>> {
    let (tell, told) = mpsc::sync_channel(1);
    thread::spawn(move || tell.send(child.wait_with_output()));
    told
}

pub fn end(process: u32) -> bool {
    let mut ender = children::program(ENDER);
    ender.args(ENDING).arg(process.to_string()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    ender.spawn().map(awaited).is_ok_and(|told| told.recv_timeout(GRACE).is_ok())
}

pub fn waited(command: &mut Command, ending: &Ending<'_>) -> io::Result<Output> {
    let child = command.spawn()?;
    let process = child.id();
    let told = awaited(child);
    if let Ok(ended) = told.recv_timeout(ending.limit) {
        return ended;
    }
    let gone = (ending.end)(process) && told.recv_timeout(ending.grace).is_ok();
    let how = if gone {
        "was ended".to_owned()
    } else {
        format!(
            "could not be ended, or a program it started still holds its output: end the process {process} and what it started by hand"
        )
    };
    let (program, limit) = (command.get_program().to_string_lossy(), ending.limit);
    Err(io::Error::new(ErrorKind::TimedOut, format!("{program} did not end within {limit:?} and {how}")))
}

pub fn ended(command: &mut Command, limit: Duration) -> io::Result<ExitStatus> {
    Ok(waited(command, &Ending { limit, grace: GRACE, end: &end })?.status)
}

pub fn answered(command: &mut Command, limit: Duration) -> io::Result<Output> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    waited(command, &Ending { limit, grace: GRACE, end: &end })
}

pub fn fed(command: &mut Command, input: Vec<u8>, limit: Duration) -> io::Result<Output> {
    let (reader, mut writer) = io::pipe()?;
    command.stdin(reader).stdout(Stdio::piped()).stderr(Stdio::piped());
    thread::spawn(move || writer.write_all(&input));
    waited(command, &Ending { limit, grace: GRACE, end: &end })
}

#[must_use]
pub fn fault(program: &str, error: &io::Error) -> String {
    if error.kind() == ErrorKind::TimedOut { error.to_string() } else { format!("{program} did not start: {error}") }
}
