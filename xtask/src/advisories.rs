use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

use crate::processes::{USUAL, ran};
use crate::turns::spoken;

pub const OLDEST: Duration = Duration::from_hours(7 * 24);
pub const FETCH: &str = "cargo xtask gate advisories";
pub const UNFETCHED: &str = "the advisory database could not be fetched, which is no finding about a dependency: \
                             when the network cannot be reached, run `cargo xtask gate advisories` again once it can";
const COPIES: &str = "advisory-dbs";
const FETCHED: &str = ".git/FETCH_HEAD";
const CARGO_FOLDER: &str = ".cargo";

#[must_use]
pub fn copies(cargo_home: Option<OsString>, home: Option<PathBuf>) -> PathBuf {
    let cargo = cargo_home.map(PathBuf::from).or_else(|| home.map(|home| home.join(CARGO_FOLDER)));
    cargo.unwrap_or_default().join(COPIES)
}

fn fetched(copies: &Path) -> io::Result<Option<Duration>> {
    let listed = match fs::read_dir(copies) {
        Ok(listed) => listed,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut newest = None;
    for entry in listed {
        let mark = entry?.path().join(FETCHED);
        if mark.is_file() {
            let at = fs::metadata(&mark)?.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
            newest = newest.max(Some(at));
        }
    }
    Ok(newest)
}

pub fn fresh(copies: &Path, now: Duration, say: &mut dyn FnMut(&str)) -> bool {
    let shown = copies.display();
    let fetched = match fetched(copies) {
        Ok(Some(fetched)) => fetched,
        Ok(None) => {
            say(&format!("there is no local copy of the advisory database under {shown}: fetch it with `{FETCH}`"));
            return false;
        }
        Err(error) => {
            say(&format!("the local copy of the advisory database under {shown} cannot be read: {error}"));
            return false;
        }
    };
    let age = spoken(now.saturating_sub(fetched));
    let stale = now.saturating_sub(fetched) > OLDEST;
    if stale {
        let most = spoken(OLDEST);
        say(&format!(
            "the local copy of the advisory database was fetched {age} ago, and {most} is the oldest the gate \
             checks against: fetch it with `{FETCH}`"
        ));
    } else {
        say(&format!("the advisories are checked against the local copy of their database, fetched {age} ago"));
    }
    !stale
}

pub struct Copy<'a> {
    pub copies: &'a Path,
    pub now: Duration,
}

pub fn checked(copy: &Copy<'_>, check: &mut Command, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    fresh(copy.copies, copy.now, say) && ran(check, root, USUAL, say)
}

pub fn fetched_anew(fetch: &mut Command, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let fetched = ran(fetch, root, USUAL, say);
    if !fetched {
        say(UNFETCHED);
    }
    fetched
}
