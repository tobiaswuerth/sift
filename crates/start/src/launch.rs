use std::ffi::OsString;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::fault::StartFault;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Detached,
    Piped,
}

struct Invocation<'a> {
    program: &'a Path,
    arguments: &'a [OsString],
    cap: Option<u64>,
    mode: Mode,
}

#[must_use]
pub fn retried(first: &std::io::Result<()>) -> bool {
    matches!(first, Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied)
}

pub fn start(program: &Path, arguments: &[OsString], cap: Option<u64>) -> Result<(), StartFault> {
    let request = Invocation { program, arguments, cap, mode: Mode::Detached };
    platform(&request).map(drop)
}

pub fn spawn(program: &Path, arguments: &[OsString], cap: Option<u64>) -> Result<Child, StartFault> {
    let request = Invocation { program, arguments, cap, mode: Mode::Piped };
    let Some(child) = platform(&request)? else { return Err(StartFault::Failed("no pipes were made".to_owned())) };
    Ok(child)
}

fn folder(program: &Path) -> &Path {
    program.parent().unwrap_or(program)
}

#[cfg(not(windows))]
pub const RUNTIME_TELEMETRY: &str = "ORT_DISABLE_TELEMETRY";
#[cfg(not(windows))]
pub const TURNED_OFF: &str = "1";
#[cfg(not(windows))]
const BYTES_PER_KIB: u64 = 1024;
#[cfg(not(windows))]
const SHELL: &str = "/bin/sh";
#[cfg(not(windows))]
const ULIMIT: &str = "ulimit -v";

#[cfg(not(windows))]
fn rounded_kibibytes(cap: u64) -> Option<u64> {
    cap.checked_next_multiple_of(BYTES_PER_KIB).map(|whole| whole / BYTES_PER_KIB)
}

#[cfg(not(windows))]
fn command(request: &Invocation<'_>) -> Result<Command, StartFault> {
    let Some(cap) = request.cap else {
        let mut command = Command::new(request.program);
        command.args(request.arguments);
        return Ok(command);
    };
    let Some(kibibytes) = rounded_kibibytes(cap) else {
        return Err(StartFault::Failed("the memory cap is too large".to_owned()));
    };
    let script = format!("{ULIMIT} {kibibytes} || exit 1; exec \"$@\"");
    let mut command = Command::new(SHELL);
    command.arg("-c").arg(script).arg(SHELL).arg(request.program).args(request.arguments);
    Ok(command)
}

#[cfg(not(windows))]
fn platform(request: &Invocation<'_>) -> Result<Option<Child>, StartFault> {
    use std::os::unix::process::CommandExt;
    let mut command = command(request)?;
    match request.mode {
        Mode::Detached => {
            command.current_dir(folder(request.program)).process_group(0);
            command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            command.spawn().map(drop)?;
            Ok(None)
        }
        Mode::Piped => {
            command.env(RUNTIME_TELEMETRY, TURNED_OFF).stdin(Stdio::piped()).stdout(Stdio::piped());
            command.spawn().map(Some).map_err(StartFault::from)
        }
    }
}

#[cfg(not(windows))]
pub fn leave(code: u8) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    Err(Command::new(SHELL).arg("-c").arg(format!("exit {code}")).exec())
}

#[cfg(windows)]
pub fn end(child: Option<&Child>, code: u8) -> std::io::Result<()> {
    native(Planned::Culled(Culled { process: child.map(AsRawHandle::as_raw_handle), code }), None, 0).map(drop)
}

#[cfg(windows)]
const QUOTE: u16 = 0x22;
#[cfg(windows)]
const BACKSLASH: u16 = 0x5c;
#[cfg(windows)]
const SPACE: u16 = 0x20;
#[cfg(windows)]
const END: u16 = 0;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_JOB_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CreateProcessW, GetCurrentProcess,
    PROCESS_INFORMATION, STARTUPINFOW, TerminateProcess,
};

#[cfg(windows)]
const APART: u32 = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;

#[cfg(windows)]
struct Launch {
    path: Vec<u16>,
    line: Vec<u16>,
    folder: Vec<u16>,
}

#[cfg(windows)]
impl Launch {
    fn new(request: &Invocation<'_>) -> Self {
        let path = wide(request.program.as_os_str());
        let mut line = quoted(&path);
        for argument in request.arguments {
            line.push(SPACE);
            line.extend(quoted(&wide(argument)));
        }
        let directory = ended(wide(folder(request.program).as_os_str()));
        Self { path: ended(path), line: ended(line), folder: directory }
    }
}

#[cfg(windows)]
struct Culled {
    process: Option<HANDLE>,
    code: u8,
}

#[cfg(windows)]
enum Planned {
    Detached(Launch),
    Piped(Command),
    Culled(Culled),
}

#[cfg(windows)]
struct JobLimits {
    values: JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    size: u32,
}

#[cfg(windows)]
fn job_limits(limit: usize) -> JobLimits {
    let mut values = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    values.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_JOB_MEMORY;
    values.JobMemoryLimit = limit;
    let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).unwrap_or(u32::MAX);
    JobLimits { values, size }
}

#[cfg(windows)]
fn check(result: i32) -> std::io::Result<()> {
    if result == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(windows)]
fn confine(assigned: i32, child: &mut Child) -> std::io::Result<()> {
    let _killed = (assigned == 0).then_some(child).map(Child::kill);
    check(assigned)
}

#[cfg(windows)]
fn capacity(bytes: u64) -> usize {
    usize::try_from(bytes).unwrap_or(usize::MAX)
}

#[cfg(windows)]
fn planned(request: &Invocation<'_>) -> Planned {
    match request.mode {
        Mode::Detached => Planned::Detached(Launch::new(request)),
        Mode::Piped => {
            let mut command = Command::new(request.program);
            command.args(request.arguments).stdin(Stdio::piped()).stdout(Stdio::piped());
            Planned::Piped(command)
        }
    }
}

#[cfg(windows)]
fn platform(request: &Invocation<'_>) -> Result<Option<Child>, StartFault> {
    let cap = request.cap.map(capacity);
    let startup = u32::try_from(size_of::<STARTUPINFOW>()).unwrap_or(u32::MAX);
    native(planned(request), cap, startup).map_err(StartFault::from)
}

#[cfg(windows)]
fn attempts(create: impl Fn(u32) -> std::io::Result<()>) -> std::io::Result<()> {
    let first = create(APART | CREATE_BREAKAWAY_FROM_JOB);
    if retried(&first) { create(APART) } else { first }
}

#[cfg(windows)]
fn finish_process(
    assigned: i32,
    made: PROCESS_INFORMATION,
    terminate: impl Fn(HANDLE) -> i32,
    close: impl Fn(HANDLE) -> i32,
) -> std::io::Result<()> {
    let _stopped = terminate(made.hProcess);
    close(made.hThread);
    close(made.hProcess);
    check(assigned)
}

#[cfg(windows)]
fn started(
    mut command: Command,
    job: Option<HANDLE>,
    assign: impl Fn(HANDLE, HANDLE) -> i32,
) -> std::io::Result<Child> {
    let mut child = command.spawn()?;
    let assigned = job.map_or(1, |job| assign(job, child.as_raw_handle()));
    confine(assigned, &mut child)?;
    Ok(child)
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the standard library cannot start a process that inherits no handle, nor end its own without a crash or \
              the closing code of its libraries, and a job limit needs these calls; every pointer is null or points to \
              a value that outlives the call, and each text ends in a zero"
)]
fn native(prepared: Planned, cap: Option<usize>, startup: u32) -> std::io::Result<Option<Child>> {
    let shown = STARTUPINFOW { cb: startup, ..STARTUPINFOW::default() };
    unsafe {
        let assign = |job: HANDLE, process: HANDLE| AssignProcessToJobObject(job, process);
        let close = |handle: HANDLE| CloseHandle(handle);
        let job = cap
            .map(|limit| -> std::io::Result<_> {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                check(i32::from(!job.is_null()))?;
                let limits = job_limits(limit);
                let pointed = (&raw const limits.values).cast();
                check(SetInformationJobObject(job, JobObjectExtendedLimitInformation, pointed, limits.size))
                    .inspect_err(|_error| {
                        CloseHandle(job);
                    })?;
                Ok(job)
            })
            .transpose()?;
        let result = match prepared {
            Planned::Detached(launch) => {
                let create = |flags: u32| -> std::io::Result<()> {
                    let mut made = PROCESS_INFORMATION::default();
                    let mut line = launch.line.clone();
                    let created = CreateProcessW(
                        launch.path.as_ptr(),
                        line.as_mut_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        0,
                        flags,
                        std::ptr::null(),
                        launch.folder.as_ptr(),
                        &raw const shown,
                        &raw mut made,
                    );
                    check(created)?;
                    let assigned = job.map_or(1, |job| assign(job, made.hProcess));
                    let stop = |process| if assigned == 0 { TerminateProcess(process, 1) } else { 1 };
                    finish_process(assigned, made, stop, close)
                };
                attempts(create).map(|()| None)
            }
            Planned::Piped(command) => started(command, job, assign).map(Some),
            Planned::Culled(Culled { process, code }) => {
                let whom = process.unwrap_or_else(|| GetCurrentProcess());
                check(TerminateProcess(whom, u32::from(code))).map(|()| None)
            }
        };
        let _closed = job.map(close);
        result
    }
}

#[cfg(windows)]
fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.encode_wide().collect()
}

#[cfg(windows)]
fn ended(mut units: Vec<u16>) -> Vec<u16> {
    units.push(END);
    units
}

#[cfg(windows)]
fn quoted(argument: &[u16]) -> Vec<u16> {
    let trailing = argument.iter().rev().take_while(|unit| **unit == BACKSLASH).count();
    let mut quoted = vec![QUOTE];
    quoted.extend_from_slice(argument);
    quoted.extend(std::iter::repeat_n(BACKSLASH, trailing));
    quoted.push(QUOTE);
    quoted
}
