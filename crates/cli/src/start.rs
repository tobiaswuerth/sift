use std::error::Error;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_serve::client::EngineStart;

const ENGINE_IDLE: Duration = Duration::from_hours(1);
const IDLE_VARIABLE: &str = "SIFT4_IDLE_S";

pub(crate) fn starter() -> Result<EngineStart, Box<dyn Error>> {
    let program = std::env::current_exe()?;
    let idle = idle()?.as_secs().to_string();
    Ok(Arc::new(move |home: &Home| {
        let arguments = ["--home".into(), home.folder.clone().into_os_string(), "serve".into(), "--idle".into()];
        start(&program, &arguments.into_iter().chain([OsString::from(&idle)]).collect::<Vec<_>>())
    }))
}

fn idle() -> Result<Duration, Box<dyn Error>> {
    let Some(set) = std::env::var_os(IDLE_VARIABLE).filter(|value| !value.is_empty()) else { return Ok(ENGINE_IDLE) };
    let seconds = set.to_str().and_then(|text| text.parse().ok());
    let unreadable = || format!("{IDLE_VARIABLE} is `{}`: give whole seconds, as 3600", set.to_string_lossy());
    Ok(Duration::from_secs(seconds.ok_or_else(unreadable)?))
}

fn unstarted(error: impl std::fmt::Display) -> Fault {
    Fault::Failed(format!("the engine could not be started: {error}"))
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
    let path = wide(program.as_os_str())?;
    let mut line = quoted(&path);
    for argument in arguments {
        line.push(SPACE);
        line.extend(quoted(&wide(argument)?));
    }
    let launch = Launch { path: ended(path), line: ended(line), folder: ended(wide(folder(program).as_os_str())?) };
    let apart = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    let started = match launch.create(apart | CREATE_BREAKAWAY_FROM_JOB) {
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => launch.create(apart),
        other => other,
    };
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
fn wide(text: &std::ffi::OsStr) -> Result<Vec<u16>, Fault> {
    use std::os::windows::ffi::OsStrExt;
    let units: Vec<u16> = text.encode_wide().collect();
    if units.contains(&END) {
        return Err(unstarted(format!("{} holds a zero character", text.display())));
    }
    Ok(units)
}

#[cfg(windows)]
fn ended(mut units: Vec<u16>) -> Vec<u16> {
    units.push(END);
    units
}

#[cfg(windows)]
fn quoted(argument: &[u16]) -> Vec<u16> {
    let mut quoted = vec![QUOTE];
    let mut backslashes = 0;
    for unit in argument {
        match *unit {
            BACKSLASH => backslashes += 1,
            QUOTE => {
                quoted.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1));
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
        quoted.push(*unit);
    }
    quoted.extend(std::iter::repeat_n(BACKSLASH, backslashes));
    quoted.push(QUOTE);
    quoted
}
