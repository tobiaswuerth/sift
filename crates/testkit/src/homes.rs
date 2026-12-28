use std::path::{Path, PathBuf};
use std::process::Command;

use crate::runtime::LIBRARY;

const NOTHING: &str = "";
pub const HOME_VARIABLE: &str = "SIFT4_HOME";
const TOOLKIT_VARIABLE: &str = "CUDA_PATH";
const UNTRUSTING: &str = "no-server-is-trusted-in-a-test";
const NEEDED: &[&str] = &["SystemRoot", "TEMP", "TMP", "TMPDIR", "ORT_DISABLE_TELEMETRY"];
const QUIETING: &[&str] = &["ORT_DISABLE_TELEMETRY", "ORT_RUNNING_UNIT_TESTS", "CI", "GITHUB_ACTIONS"];

pub fn sealed(command: &mut Command) -> &mut Command {
    command
        .env_remove(HOME_VARIABLE)
        .env_remove(TOOLKIT_VARIABLE)
        .env_remove("SSL_CERT_DIR")
        .env("SSL_CERT_FILE", UNTRUSTING)
        .env("LOCALAPPDATA", NOTHING)
        .env("XDG_DATA_HOME", NOTHING)
        .env("HOME", NOTHING)
}

pub fn bare(command: &mut Command) -> &mut Command {
    let needed = NEEDED.iter().filter_map(|name| std::env::var_os(name).map(|value| (name, value)));
    command.env_clear().envs(needed)
}

pub fn without_runtime(command: &mut Command) -> &mut Command {
    command.env_remove(LIBRARY)
}

pub fn of_a_user<'a>(command: &'a mut Command, folder: &Path) -> &'a mut Command {
    for variable in QUIETING {
        command.env_remove(variable);
    }
    command.env("LOCALAPPDATA", folder).env("XDG_CACHE_HOME", NOTHING).env("HOME", folder)
}

pub fn environment<'a>(command: &'a mut Command, home: &Path) -> &'a mut Command {
    command.env(HOME_VARIABLE, home)
}

#[cfg(windows)]
pub fn data(command: &mut Command, folder: &Path) -> PathBuf {
    command.env("LOCALAPPDATA", folder);
    folder.join("sift4")
}

#[cfg(not(windows))]
pub fn data(command: &mut Command, folder: &Path) -> PathBuf {
    command.env("XDG_DATA_HOME", folder).env("HOME", folder.join("user"));
    folder.join("sift4")
}

#[cfg(not(windows))]
pub fn beside_data(command: &mut Command, folder: &Path, named: &str) -> PathBuf {
    command.env("XDG_DATA_HOME", named).env("HOME", folder);
    folder.join(".local").join("share").join("sift4")
}
