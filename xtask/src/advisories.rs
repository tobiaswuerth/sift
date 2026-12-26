use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::files::{git_folder, replace};
use crate::processes::{USUAL, ran};
use crate::turns::spoken;

pub const OLDEST: Duration = Duration::from_hours(7 * 24);
pub const FETCH: &str = "cargo xtask gate advisories";
pub const UNFETCHED: &str = "asking the crate index or fetching the advisory database failed, which is no finding \
                             about a dependency: read above what the program said; where the network could not be \
                             reached, run `cargo xtask gate advisories` again once it can";
const FETCHED: &str = "sift-advisories/fetched";

pub fn mark(root: &Path) -> io::Result<PathBuf> {
    Ok(git_folder(root)?.join(FETCHED))
}

fn fetched(root: &Path) -> io::Result<Option<Duration>> {
    match fs::read_to_string(mark(root)?) {
        Ok(seconds) => seconds.trim().parse().map(|at| Some(Duration::from_secs(at))).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

struct Freshness {
    sound: bool,
    said: String,
}

fn judged(fetched: Option<Duration>, now: Duration) -> Freshness {
    let refused = |said: String| Freshness { sound: false, said };
    let Some(fetched) = fetched else {
        return refused(format!(
            "the advisory database and the crate index were never fetched for this repository: fetch them with \
             `{FETCH}`"
        ));
    };
    let Some(age) = now.checked_sub(fetched) else {
        return refused(format!(
            "the advisory database and the crate index are recorded as fetched at a time that has not come yet, so \
             their age is unknown: set the clock right and fetch them with `{FETCH}`"
        ));
    };
    let shown = spoken(age);
    if age > OLDEST {
        let most = spoken(OLDEST);
        return refused(format!(
            "the local copies of the advisory database and of the crate index were fetched {shown} ago, and {most} \
             is the oldest the gate checks against: fetch them with `{FETCH}`"
        ));
    }
    let said = format!(
        "the dependencies are checked against the local copies of the advisory database and of the crate index, \
         fetched {shown} ago"
    );
    Freshness { sound: true, said }
}

pub fn fresh(root: &Path, now: Duration, say: &mut dyn FnMut(&str)) -> bool {
    let unread = |error| Freshness {
        sound: false,
        said: format!("when the advisory database was fetched cannot be read: {error}: fetch it anew with `{FETCH}`"),
    };
    let verdict = fetched(root).map_or_else(unread, |fetched| judged(fetched, now));
    say(&verdict.said);
    verdict.sound
}

pub fn checked(check: &mut Command, root: &Path, now: Duration, say: &mut dyn FnMut(&str)) -> bool {
    fresh(root, now, say) && ran(check, root, USUAL, say)
}

pub fn fetched_anew(fetches: &mut [Command], root: &Path, now: Duration, say: &mut dyn FnMut(&str)) -> bool {
    if !fetches.iter_mut().all(|fetch| ran(fetch, root, USUAL, say)) {
        say(UNFETCHED);
        return false;
    }
    let dated = mark(root).and_then(|mark| replace(&mark, now.as_secs().to_string().as_bytes()));
    if let Err(error) = &dated {
        say(&format!("when the advisory database was fetched cannot be written: {error}"));
    }
    dated.is_ok()
}
