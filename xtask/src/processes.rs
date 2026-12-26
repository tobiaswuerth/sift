use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use crate::children::{self, BUILD_FOLDER};
use crate::ratchet;

pub const GUARD_HOME: &str = "target/guard-home";
const UNGUARDED: &str = "a test used the home of the environment: give each test a temporary home of its own";

pub struct Run {
    pub program: &'static str,
    pub arguments: &'static [&'static str],
    pub environment: &'static [EnvPair],
    pub packages: &'static [&'static str],
}

impl Run {
    #[must_use]
    pub const fn plain(program: &'static str, arguments: &'static [&'static str]) -> Self {
        Self { program, arguments, environment: &[], packages: &[] }
    }

    #[must_use]
    pub fn build_folder(&self) -> Option<OsString> {
        let own = self.environment.iter().find(|pair| pair.name == BUILD_FOLDER).map(|pair| pair.value.into());
        own.or_else(|| std::env::var_os(BUILD_FOLDER))
    }
}

pub struct EnvPair {
    pub name: &'static str,
    pub value: &'static str,
}

pub const COVERAGE_REPORT: &str = "target/llvm-cov-report.txt";
pub const WHOLE_TESTS: &[&str] = &[
    "llvm-cov",
    "nextest",
    "--workspace",
    "--locked",
    "--failure-mode",
    "all",
    "--summary-only",
    "--output-path",
    COVERAGE_REPORT,
];

pub fn told(faults: &[String], say: &mut dyn FnMut(&str)) -> bool {
    for fault in faults {
        say(fault);
    }
    faults.is_empty()
}

pub fn ran(command: &mut Command, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    match command.current_dir(root).status() {
        Ok(status) => status.success(),
        Err(error) => {
            say(&format!("{} did not start: {error}", command.get_program().to_string_lossy()));
            false
        }
    }
}

const CLEARED: &[&str] = &["RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"];
pub const PROFILES: EnvPair = EnvPair { name: "LLVM_PROFILE_FILE_NAME", value: "sift-%m-%p.profraw" };

#[must_use]
pub fn command(run: &Run, root: &Path) -> Command {
    let mut command = children::program(run.program);
    command.envs(CLEARED.iter().map(|name| (name, ""))).env("CLIPPY_CONF_DIR", root).env(PROFILES.name, PROFILES.value);
    command.args(run.arguments).envs(run.environment.iter().map(|pair| (pair.name, pair.value)));
    command.args(run.packages.iter().flat_map(|package| ["--package".to_owned(), ratchet::name(package)]));
    command
}

pub fn guarded(command: &mut Command, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let guard = root.join(GUARD_HOME);
    if let Err(error) = fs::remove_dir_all(&guard)
        && error.kind() != ErrorKind::NotFound
    {
        say(&format!("{GUARD_HOME} could not be cleared: {error}"));
        return false;
    }
    let passed = ran(command, root, say);
    if guard.exists() {
        say(UNGUARDED);
    }
    passed && !guard.exists()
}
