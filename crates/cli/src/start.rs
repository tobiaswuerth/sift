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
fn start(program: &Path, arguments: &[OsString]) -> Result<(), Fault> {
    use winsafe::prelude::kernel_Hprocess;
    use winsafe::{HPROCESS, STARTUPINFO, co};
    let text = |part: &std::ffi::OsStr| {
        part.to_str().map(str::to_owned).ok_or_else(|| unstarted(format!("{} is no Unicode", part.display())))
    };
    let (path, folder) = (text(program.as_os_str())?, text(folder(program).as_os_str())?);
    let mut line = quoted(&path);
    for argument in arguments {
        line.push(' ');
        line.push_str(&quoted(&text(argument)?));
    }
    let apart = co::CREATE::NO_WINDOW | co::CREATE::NEW_PROCESS_GROUP;
    let create = |flags: co::CREATE| {
        let mut shown = STARTUPINFO::default();
        HPROCESS::CreateProcess(Some(&path), Some(&line), None, None, false, flags, None, Some(&folder), &mut shown)
            .map(drop)
    };
    create(apart | co::CREATE::BREAKAWAY_FROM_JOB).or_else(|_| create(apart)).map_err(unstarted)
}

#[cfg(windows)]
fn quoted(argument: &str) -> String {
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for character in argument.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes + 1));
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
        quoted.push(character);
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes));
    quoted.push('"');
    quoted
}
