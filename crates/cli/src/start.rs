use std::error::Error;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_serve::client::EngineStart;

const ENGINE_IDLE: Duration = Duration::from_hours(1);

struct Setting {
    variable: &'static str,
    example: &'static str,
}

const IDLE: Setting = Setting { variable: "SIFT4_IDLE_S", example: "whole seconds, as 3600" };
const ANSWER_DEADLINE: Setting = Setting { variable: "SIFT4_DEADLINE_MS", example: "whole milliseconds, as 100" };

fn configured(setting: &Setting) -> Result<Option<u64>, Box<dyn Error>> {
    let Some(set) = std::env::var_os(setting.variable).filter(|value| !value.is_empty()) else { return Ok(None) };
    let text = set.to_string_lossy();
    let (variable, example) = (setting.variable, setting.example);
    let count = text.parse().map_err(|error| format!("{variable} is `{text}`: give {example} ({error})"))?;
    Ok(Some(count))
}

pub(crate) fn starter() -> Result<EngineStart, Box<dyn Error>> {
    let program = std::env::current_exe()?;
    let idle = configured(&IDLE)?.unwrap_or(ENGINE_IDLE.as_secs()).to_string();
    let deadline = configured(&ANSWER_DEADLINE)?.map(|millis| ["--deadline".to_owned(), millis.to_string()]);
    Ok(Arc::new(move |home: &Home| {
        let arguments = ["--home".into(), home.folder.clone().into_os_string(), "serve".into(), "--idle".into()];
        let told = std::iter::once(OsString::from(&idle)).chain(deadline.iter().flatten().map(OsString::from));
        start(&program, &arguments.into_iter().chain(told).collect::<Vec<_>>())
    }))
}

fn unstarted(error: impl std::fmt::Display) -> Fault {
    Fault::Failed(format!("the engine could not be started: {error}"))
}

#[must_use]
pub fn retried(first: &std::io::Result<()>) -> bool {
    matches!(first, Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied)
}

fn folder(program: &Path) -> &Path {
    program.parent().unwrap_or(program)
}

#[cfg(not(windows))]
fn start(program: &Path, arguments: &[OsString]) -> Result<(), Fault> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut command = Command::new(program);
    command.args(arguments).current_dir(folder(program)).process_group(0);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.spawn().map(drop).map_err(unstarted)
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
struct Launch {
    path: Vec<u16>,
    line: Vec<u16>,
    folder: Vec<u16>,
}

#[cfg(windows)]
fn start(program: &Path, arguments: &[OsString]) -> Result<(), Fault> {
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
    };
    let path = wide(program.as_os_str());
    let mut line = quoted(&path);
    for argument in arguments {
        line.push(SPACE);
        line.extend(quoted(&wide(argument)));
    }
    let launch = Launch { path: ended(path), line: ended(line), folder: ended(wide(folder(program).as_os_str())) };
    let apart = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    let first = launch.create(apart | CREATE_BREAKAWAY_FROM_JOB);
    let started = if retried(&first) { launch.create(apart) } else { first };
    started.map_err(unstarted)
}

#[cfg(windows)]
impl Launch {
    fn create(&self, flags: u32) -> std::io::Result<()> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
        let size = u32::try_from(size_of::<STARTUPINFOW>()).map_err(std::io::Error::other)?;
        let shown = STARTUPINFOW { cb: size, ..STARTUPINFOW::default() };
        let mut made = PROCESS_INFORMATION::default();
        let mut line = self.line.clone();
        let (path, folder, inherit) = (self.path.as_ptr(), self.folder.as_ptr(), 0);
        let (unset, same) = (std::ptr::null(), std::ptr::null());
        #[expect(
            unsafe_code,
            reason = "the standard library cannot start a process that inherits no handle; every pointer is null or \
                      points to a value that outlives the call, and each text ends in a zero"
        )]
        let created = unsafe {
            let created = CreateProcessW(
                path,
                line.as_mut_ptr(),
                unset,
                unset,
                inherit,
                flags,
                same,
                folder,
                &raw const shown,
                &raw mut made,
            );
            if created != 0 {
                CloseHandle(made.hThread);
                CloseHandle(made.hProcess);
            }
            created
        };
        if created == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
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
