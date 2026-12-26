use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::children::{self, BUILD_FOLDER};
use crate::configs::GUARD_HOME;
use crate::{ratchet, turns, waits};

const UNGUARDED: &str = "a test used the home of the environment: give each test a temporary home of its own";
const UNSEARCHED: &str = "the search for unused dependencies left out what it could not read, so its verdict covers \
                          less than the workspace: mend what it names above";
const CHATTER: EnvPair = EnvPair { name: "RUST_LOG", value: "off" };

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

pub struct Allowance {
    pub step: &'static str,
    pub most: Duration,
}

pub const USUAL: Duration = Duration::from_mins(10);
const LINT: Duration = Duration::from_mins(30);
pub const LONGER: &[Allowance] = &[
    Allowance { step: "lint", most: LINT },
    Allowance { step: "ratchet-lint", most: LINT },
    Allowance { step: "tests", most: waits::BUILD },
    Allowance { step: "ratchet-tests", most: waits::BUILD },
    Allowance { step: "packaged", most: LINT },
];

#[must_use]
pub fn allowance(step: &str) -> Duration {
    LONGER.iter().find(|longer| longer.step == step).map_or(USUAL, |longer| longer.most)
}

pub fn ran(command: &mut Command, root: &Path, limit: Duration, say: &mut dyn FnMut(&str)) -> bool {
    match turns::ended(root, command.current_dir(root), limit) {
        Ok(status) => status.success(),
        Err(error) => {
            say(&waits::fault(&command.get_program().to_string_lossy(), &error));
            false
        }
    }
}

pub fn faultless(command: &mut Command, root: &Path, limit: Duration, say: &mut dyn FnMut(&str)) -> bool {
    let output = match waits::answered(command.env(CHATTER.name, CHATTER.value).current_dir(root), limit) {
        Ok(output) => output,
        Err(error) => {
            say(&waits::fault(&command.get_program().to_string_lossy(), &error));
            return false;
        }
    };
    let errors = String::from_utf8_lossy(&output.stderr);
    for line in String::from_utf8_lossy(&output.stdout).lines().chain(errors.lines()) {
        say(line);
    }
    let whole = errors.trim().is_empty();
    if !whole {
        say(UNSEARCHED);
    }
    whole && output.status.success()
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

pub fn cleared(folder: &Path, named: &str, say: &mut dyn FnMut(&str)) -> bool {
    if let Err(error) = fs::remove_dir_all(folder)
        && error.kind() != ErrorKind::NotFound
    {
        say(&format!("{named} could not be cleared: {error}"));
        return false;
    }
    true
}

pub fn guarded(command: &mut Command, root: &Path, limit: Duration, say: &mut dyn FnMut(&str)) -> bool {
    let guard = root.join(GUARD_HOME);
    if !cleared(&guard, GUARD_HOME, say) {
        return false;
    }
    let passed = ran(command, root, limit, say);
    if guard.exists() {
        say(UNGUARDED);
    }
    passed && !guard.exists()
}
