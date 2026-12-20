use std::path::{Path, PathBuf};
use std::process::Command;

const NOTHING: &str = "";
pub const HOME_VARIABLE: &str = "SIFT4_HOME";
const TOOLKIT_VARIABLE: &str = "CUDA_PATH";

pub fn sealed(command: &mut Command) -> &mut Command {
    command
        .env_remove(HOME_VARIABLE)
        .env_remove(TOOLKIT_VARIABLE)
        .env("LOCALAPPDATA", NOTHING)
        .env("XDG_DATA_HOME", NOTHING)
        .env("HOME", NOTHING)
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
