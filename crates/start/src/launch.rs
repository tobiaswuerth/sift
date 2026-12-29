use std::ffi::OsString;
use std::io;
use std::path::{Path, absolute};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};

use crate::fault::StartFault;
use crate::searched::{LibraryPath, SEARCH_PATH};

pub(crate) const NAP: Duration = Duration::from_millis(10);
const ENDING_PATIENCE: Duration = Duration::from_secs(5);
pub const GPU_ORDER: &str = "CUDA_DEVICE_ORDER";
pub const AS_THE_DRIVER_LISTS: &str = "PCI_BUS_ID";
pub const GPU_SHOWN: &str = "CUDA_VISIBLE_DEVICES";
const NO_GPU: &str = "-1";

pub fn start(program: &Path, arguments: &[OsString]) -> Result<(), StartFault> {
    Ok(launch(&absolute(program)?, arguments)?)
}

pub fn spawn_beside(program: &Path, arguments: &[OsString], sought: LibraryPath<'_>) -> Result<Child, StartFault> {
    Ok(piped(Command::new(program), arguments).env(SEARCH_PATH, sought.path()?).spawn()?)
}

#[derive(Clone, Copy, Debug)]
pub struct OnDevice<'a> {
    pub sought: Option<LibraryPath<'a>>,
    pub card: Option<u32>,
}

pub fn spawn_on(program: &Path, arguments: &[OsString], device: &OnDevice<'_>) -> Result<Child, StartFault> {
    let mut command = piped(Command::new(program), arguments);
    if let Some(sought) = device.sought {
        command.env(SEARCH_PATH, sought.path()?);
    }
    let shown = device.card.map_or_else(|| NO_GPU.to_owned(), |card| card.to_string());
    Ok(command.env(GPU_SHOWN, shown).spawn()?)
}

pub fn await_end(clock: &dyn Clock, lives: &mut dyn FnMut() -> bool) {
    let deadline = Deadline::within(clock, ENDING_PATIENCE);
    while lives() && !deadline.passed(clock) {
        clock.rest(NAP);
    }
}

pub(crate) fn cut(child: &mut Child, clock: &dyn Clock) {
    child.kill().unwrap_or_default();
    await_end(clock, &mut || child.try_wait().is_ok_and(|ended| ended.is_none()));
}

fn folder(program: &Path) -> &Path {
    program.parent().unwrap_or(program)
}

#[cfg(not(windows))]
use std::os::unix::fs::PermissionsExt;
#[cfg(not(windows))]
use std::os::unix::process::CommandExt;

#[cfg(not(windows))]
use sift_sched::pool::detach;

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
const EXECUTABLE: u32 = 0o111;
#[cfg(not(windows))]
const TIMES_AFTER_THE_NAME: usize = 11;
#[cfg(not(windows))]
const TIMES_TOLD: usize = 4;

#[cfg(not(windows))]
fn rounded_kibibytes(cap: u64) -> Option<u64> {
    cap.checked_next_multiple_of(BYTES_PER_KIB).map(|whole| whole / BYTES_PER_KIB)
}

#[cfg(not(windows))]
fn runnable(program: &Path) -> io::Result<()> {
    let about = std::fs::metadata(program)?;
    let runs = about.is_file() && about.permissions().mode() & EXECUTABLE != 0;
    if runs { Ok(()) } else { Err(io::ErrorKind::PermissionDenied.into()) }
}

#[cfg(not(windows))]
fn capped(program: &Path, cap: u64) -> Result<Command, StartFault> {
    let Some(kibibytes) = rounded_kibibytes(cap) else {
        return Err(StartFault::Failed("the memory cap is too large".to_owned()));
    };
    let program = absolute(program)?;
    runnable(&program)?;
    let mut command = Command::new(SHELL);
    let under = format!(
        "held=$({ULIMIT}); [ \"$held\" != unlimited ] && [ \"$held\" -le {kibibytes} ] || {ULIMIT} {kibibytes} || exit 1; \
         exec \"$@\""
    );
    command.arg("-c").arg(under).arg(SHELL).arg(program);
    Ok(command)
}

#[cfg(not(windows))]
fn piped(mut command: Command, arguments: &[OsString]) -> Command {
    command.args(arguments).env(RUNTIME_TELEMETRY, TURNED_OFF).env(GPU_ORDER, AS_THE_DRIVER_LISTS);
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    command
}

#[cfg(not(windows))]
pub fn spawn(program: &Path, arguments: &[OsString], cap: Option<u64>) -> Result<Child, StartFault> {
    let command = cap.map_or_else(|| Ok(Command::new(program)), |cap| capped(program, cap))?;
    Ok(piped(command, arguments).spawn()?)
}

#[cfg(not(windows))]
fn reap(mut ended: Child) {
    drop(ended.wait());
}

#[cfg(not(windows))]
fn launch(program: &Path, arguments: &[OsString]) -> io::Result<()> {
    let mut command = Command::new(program);
    command.args(arguments).current_dir(folder(program)).process_group(0);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let child = command.spawn()?;
    detach("sift-start-reaper".to_owned(), Box::new(move || reap(child)))
}

#[cfg(not(windows))]
pub fn leave(code: u8) -> io::Result<()> {
    Err(Command::new(SHELL).arg("-c").arg(format!("exit {code}")).exec())
}

#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_JOB_MEMORY, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
};
#[cfg(windows)]
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CreateProcessW, GetCurrentProcess,
    PROCESS_INFORMATION, STARTUPINFOW, TerminateProcess,
};

#[cfg(windows)]
use crate::line::Launch;

#[cfg(windows)]
const APART: u32 = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;

#[cfg(windows)]
struct Capped {
    process: HANDLE,
    limit: usize,
}

#[cfg(windows)]
struct Culled {
    process: Option<HANDLE>,
    code: u8,
}

#[cfg(windows)]
enum Planned {
    Detached(Launch),
    Capped(Capped),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemMemory {
    pub total: u64,
    pub free: u64,
}

#[cfg(not(windows))]
#[must_use]
pub const fn memory() -> Option<SystemMemory> {
    None
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the standard library cannot read how much memory the system has free; the one pointer points to a \
              value that outlives the call and says its own size"
)]
#[must_use]
pub fn memory() -> Option<SystemMemory> {
    let length = u32::try_from(size_of::<MEMORYSTATUSEX>()).unwrap_or(u32::MAX);
    let mut status = MEMORYSTATUSEX { dwLength: length, ..MEMORYSTATUSEX::default() };
    let read = unsafe { GlobalMemoryStatusEx(&raw mut status) };
    (read != 0).then_some(SystemMemory { total: status.ullTotalPhys, free: status.ullAvailPhys })
}

#[cfg(windows)]
fn check(result: i32) -> io::Result<()> {
    if result == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(windows)]
fn capacity(bytes: u64) -> usize {
    usize::try_from(bytes).unwrap_or(usize::MAX)
}

#[cfg(windows)]
fn piped(mut command: Command, arguments: &[OsString]) -> Command {
    command.args(arguments).env(GPU_ORDER, AS_THE_DRIVER_LISTS).stdin(Stdio::piped()).stdout(Stdio::piped());
    command
}

#[cfg(windows)]
pub fn spawn(program: &Path, arguments: &[OsString], cap: Option<u64>) -> Result<Child, StartFault> {
    let mut child = piped(Command::new(program), arguments).spawn()?;
    let Some(limit) = cap.map(capacity) else { return Ok(child) };
    if let Err(error) = native(&Planned::Capped(Capped { process: child.as_raw_handle(), limit })) {
        child.kill().unwrap_or_default();
        return Err(error.into());
    }
    Ok(child)
}

#[cfg(windows)]
fn launch(program: &Path, arguments: &[OsString]) -> io::Result<()> {
    native(&Planned::Detached(Launch::new(program, folder(program), arguments)?))
}

#[cfg(windows)]
pub fn end(child: Option<&Child>, code: u8) -> io::Result<()> {
    native(&Planned::Culled(Culled { process: child.map(AsRawHandle::as_raw_handle), code }))
}

#[cfg(windows)]
fn retried(first: &io::Result<()>) -> bool {
    matches!(first, Err(error) if error.kind() == io::ErrorKind::PermissionDenied)
}

#[cfg(windows)]
pub fn attempts(create: impl Fn(u32) -> io::Result<()>) -> io::Result<()> {
    let first = create(APART | CREATE_BREAKAWAY_FROM_JOB);
    if retried(&first) { create(APART) } else { first }
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the standard library cannot start a process that inherits no handle, nor end its own without a crash or \
              the closing code of its libraries, and a job limit needs these calls; every pointer is null or points to \
              a value that outlives the call, and each text ends in a zero"
)]
fn native(planned: &Planned) -> io::Result<()> {
    let startup = u32::try_from(size_of::<STARTUPINFOW>()).unwrap_or(u32::MAX);
    unsafe {
        match planned {
            Planned::Detached(launch) => attempts(|flags| {
                let shown = STARTUPINFOW { cb: startup, ..STARTUPINFOW::default() };
                let mut made = PROCESS_INFORMATION::default();
                let mut line = launch.line.clone();
                check(CreateProcessW(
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
                ))?;
                CloseHandle(made.hThread);
                CloseHandle(made.hProcess);
                Ok(())
            }),
            Planned::Capped(Capped { process, limit }) => {
                let limits = job_limits(*limit);
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                check(i32::from(!job.is_null()))?;
                let pointed = (&raw const limits.values).cast();
                let set = check(SetInformationJobObject(job, JobObjectExtendedLimitInformation, pointed, limits.size));
                let assigned = set.and_then(|()| check(AssignProcessToJobObject(job, *process)));
                CloseHandle(job);
                assigned
            }
            Planned::Culled(Culled { process, code }) => {
                let whom = process.unwrap_or_else(|| GetCurrentProcess());
                check(TerminateProcess(whom, u32::from(*code)))
            }
        }
    }
}

#[derive(Debug)]
pub struct Watched {
    #[cfg(windows)]
    job: OwnedHandle,
    #[cfg(not(windows))]
    process: u32,
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the standard library cannot put a process into a job; the job is made here and owned at once, and the \
              process is the child's, which outlives the call"
)]
#[must_use]
pub fn watched(child: &Child) -> Option<Watched> {
    unsafe {
        let made = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let job = (!made.is_null()).then(|| OwnedHandle::from_raw_handle(made))?;
        let assigned = AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle());
        (assigned != 0).then_some(Watched { job })
    }
}

#[cfg(windows)]
impl Watched {
    #[expect(
        unsafe_code,
        reason = "the standard library cannot read what the processes of a job have used; the one pointer points to a \
                  value that outlives the call and whose size is said"
    )]
    #[must_use]
    pub fn worked(&self) -> Option<u64> {
        let mut told = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = u32::try_from(size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>()).unwrap_or(u32::MAX);
        let (job, kind) = (self.job.as_raw_handle(), JobObjectBasicAccountingInformation);
        let read = unsafe { QueryInformationJobObject(job, kind, (&raw mut told).cast(), size, std::ptr::null_mut()) };
        let used = told.TotalUserTime.saturating_add(told.TotalKernelTime).cast_unsigned();
        (read != 0).then_some(used)
    }
}

#[cfg(not(windows))]
#[must_use]
pub fn watched(child: &Child) -> Option<Watched> {
    Some(Watched { process: child.id() })
}

#[cfg(not(windows))]
impl Watched {
    #[must_use]
    pub fn worked(&self) -> Option<u64> {
        let told = std::fs::read_to_string(format!("/proc/{}/stat", self.process)).ok()?;
        let (_, after_the_name) = told.rsplit_once(')')?;
        let used = after_the_name.split_whitespace().skip(TIMES_AFTER_THE_NAME).take(TIMES_TOLD);
        used.map(|ticks| ticks.parse::<u64>().ok()).try_fold(0, |sum: u64, ticks| Some(sum.saturating_add(ticks?)))
    }
}
