use std::path::{Path, PathBuf, absolute};
use std::sync::Arc;

use sift_core::time::Clock;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, NOTE};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::folder::Folder;

pub(crate) const PLAIN: &str = "sift";
const UNWRITTEN: &str = "the name of the folder is no Unicode, and sift could not write it down: give another folder";
const READ_BY_SHELLS: &[char] = if cfg!(windows) { &[] } else { &['"', '\\', '$', '`'] };

pub enum Abode {
    Named(PathBuf),
    Usual { usual: PathBuf, noted: Result<Option<PathBuf>, Fault> },
}

pub(crate) fn abode(given: Option<PathBuf>) -> Result<Abode, Fault> {
    let set = std::env::var_os("SIFT4_HOME").filter(|value| !value.is_empty()).map(PathBuf::from);
    if let Some(folder) = given.or(set) {
        return Ok(Abode::Named(absolute(folder).map_err(Fault::refused)?));
    }
    let data = data_folder().filter(|data| data.is_absolute());
    let usual = data.ok_or_else(|| Fault::refused("no home folder is known: give --home or set SIFT4_HOME"))?;
    let usual = usual.join("sift4");
    let noted = noted(&usual);
    Ok(Abode::Usual { usual, noted })
}

pub(crate) fn home_folder(given: Option<PathBuf>) -> Result<PathBuf, Fault> {
    match abode(given)? {
        Abode::Named(folder) => Ok(folder),
        Abode::Usual { usual, noted } => Ok(noted?.unwrap_or(usual)),
    }
}

pub(crate) fn check_unicode(folder: &Path) -> Result<(), Fault> {
    folder.to_str().map(drop).ok_or_else(|| Fault::refused(UNWRITTEN))
}

pub(crate) fn housed(folder: &Path) -> Home {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::from(Arc::clone(&clock)));
    Home::new(folder, files, clock)
}

fn noted(usual: &Path) -> Result<Option<PathBuf>, Fault> {
    let place = usual.join(NOTE);
    let place = place.display();
    let read = housed(usual).get(NOTE);
    let Some(written) = read.map_err(|fault| Fault::failed(format!("{place} cannot be read: {fault}")))? else {
        return Ok(None);
    };
    let folder = PathBuf::from(String::from_utf8_lossy(&written).trim());
    if !folder.is_absolute() {
        return Err(Fault::refused(format!(
            "{place} should hold the whole path of the folder where sift keeps its data, and does not: name it with \
             `sift setup --data FOLDER`"
        )));
    }
    if !folder.is_dir() {
        return Err(Fault::refused(format!(
            "sift keeps its data in {}, as {place} says, and that folder is not there: connect its drive, or name \
             another folder with `sift setup --data FOLDER`",
            folder.display()
        )));
    }
    Ok(Some(folder))
}

#[cfg(windows)]
pub(crate) fn data_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(not(windows))]
pub(crate) fn data_folder() -> Option<PathBuf> {
    let shared = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"));
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute()).or(shared)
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

pub(crate) fn quoted(folder: &Path) -> String {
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
