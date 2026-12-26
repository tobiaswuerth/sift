use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::Command;

use crate::children;
use crate::waits::{ANSWER, answered};

const LOCATOR: &str = "Microsoft Visual Studio/Installer/vswhere.exe";
const LOCATING: &[&str] = &["-latest", "-products", "*", "-find", "VC\\Tools\\MSVC\\**\\bin\\Hostx64\\x64\\cl.exe"];
const PROGRAMS_VARIABLE: &str = "ProgramFiles(x86)";
const VERSION_WORDS: &[&str] = if cfg!(windows) { &[] } else { &["--version"] };
const UNLOCATED: &str = "Visual Studio names no C compiler";
const NO_VERSION: &str = "the C compiler does not say its version";

#[must_use]
pub fn locator(programs: Option<OsString>) -> Command {
    let mut command = children::program(PathBuf::from(programs.unwrap_or_default()).join(LOCATOR));
    command.args(LOCATING);
    command
}

pub fn located(locator: &mut Command) -> io::Result<String> {
    let said = answered(locator, ANSWER)?;
    let lines = String::from_utf8_lossy(&said.stdout);
    lines.lines().rfind(|line| !line.trim().is_empty()).map(str::to_owned).ok_or_else(|| io::Error::other(UNLOCATED))
}

pub fn version(compiler: &mut Command) -> io::Result<String> {
    let said = answered(compiler, ANSWER)?;
    let lines = String::from_utf8_lossy(&[said.stderr, said.stdout].concat()).into_owned();
    let first = lines.lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_owned);
    first.ok_or_else(|| io::Error::other(NO_VERSION))
}

pub fn c_compiler() -> io::Result<String> {
    let locator = &mut locator(std::env::var_os(PROGRAMS_VARIABLE));
    let program = if cfg!(windows) { located(locator)? } else { "cc".to_owned() };
    version(children::program(program).args(VERSION_WORDS))
}
