use std::error::Error;
use std::path::{Path, PathBuf, absolute};

use sift_engine::fault::Fault;
use sift_store::failure::Failure;
use sift_sync::folder::Folder;

pub(crate) const PLAIN: &str = "sift";
const READ_BY_SHELLS: &[char] = if cfg!(windows) { &[] } else { &['"', '\\', '$', '`'] };

pub(crate) fn home_folder(given: Option<PathBuf>) -> Result<PathBuf, Box<dyn Error>> {
    let set = std::env::var_os("SIFT4_HOME").filter(|value| !value.is_empty()).map(PathBuf::from);
    let fallback = data_folder().filter(|data| data.is_absolute()).map(|data| data.join("sift4"));
    let folder = given.or(set).or(fallback).ok_or("no home folder is known: give --home or set SIFT4_HOME")?;
    Ok(absolute(folder)?)
}

#[cfg(windows)]
fn data_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(not(windows))]
fn data_folder() -> Option<PathBuf> {
    let shared = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"));
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or(shared)
}

pub(crate) fn home_ready(folder: &Path) -> Result<(), Fault> {
    let mut chain: Vec<&Path> = folder.ancestors().collect();
    chain.reverse();
    for at in chain {
        match Folder::present(at) {
            Ok(()) => {}
            Err(Failure::Missing(_)) => return Ok(()),
            Err(Failure::Refused { reason, .. }) if reason == "is a file, not a folder" => {
                return Err(blocked_file(folder, at));
            }
            Err(other) => {
                return Err(Fault::failed(format!("the home folder `{}` cannot be read: {other}", folder.display())));
            }
        }
    }
    Ok(())
}

fn blocked_file(folder: &Path, blocker: &Path) -> Fault {
    if folder == blocker {
        return Fault::refused(format!("`{}` is a file, not a folder: give a folder for the home", folder.display()));
    }
    Fault::refused(format!(
        "`{}` cannot be a folder: `{}` is a file, not a folder: give a folder for the home",
        folder.display(),
        blocker.display()
    ))
}

fn quoted(folder: &Path) -> String {
    let written = folder.to_string_lossy();
    let closing = if cfg!(windows) && written.ends_with('\\') { "\\" } else { "" };
    let letters =
        written.chars().flat_map(|letter| READ_BY_SHELLS.contains(&letter).then_some('\\').into_iter().chain([letter]));
    format!("\"{}{closing}\"", letters.collect::<String>())
}

pub(crate) fn invoked(folder: &Path) -> String {
    if home_folder(None).is_ok_and(|usual| usual == folder) {
        return PLAIN.to_owned();
    }
    format!("{PLAIN} --home {}", quoted(folder))
}
