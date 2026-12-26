use std::io;
use std::path::Path;
use std::time::Duration;

use tempfile::tempdir;
use xtask::advisories::{FETCH, OLDEST, UNFETCHED, checked, fetched_anew, fresh, mark};
use xtask::children::program;
use xtask::processes::Run;
use xtask::steps::{Check, Step};
use xtask::turns::{Clock, Wall};

use crate::steps::{NO_ENVIRONMENT, cargo, passed};
use crate::{START, Tested, fail, failure, heard, pass, put, repository};

const DAY: Duration = Duration::from_hours(24);
const MARK: &str = ".git/sift-advisories/fetched";
const VERSION: &[Run] = &[Run::plain("cargo", &["--version"])];
const UNKNOWN: &[Run] = &[Run::plain("cargo", &["no-such-subcommand-for-the-gate"])];

fn fetched(root: &Path, at: Duration) -> io::Result<()> {
    put(root, MARK, &at.as_secs().to_string())
}

fn told(root: &Path) -> crate::Heard {
    heard(|say| fresh(root, START, say))
}

fn version() -> std::process::Command {
    let mut command = program("cargo");
    command.arg("--version");
    command
}

fn unknown() -> std::process::Command {
    let mut command = program("cargo");
    command.arg("no-such-subcommand-for-the-gate");
    command
}

fn traced() -> std::process::Command {
    let mut command = program("cargo");
    command.args(["new", "--lib", "--vcs", "none", "--quiet", "traced"]);
    command
}

fn never() -> String {
    format!(
        "the advisory database and the crate index were never fetched for this repository: fetch them with `{FETCH}`"
    )
}

fn aged(age: &str) -> String {
    format!(
        "the dependencies are checked against the local copies of the advisory database and of the crate index, \
         fetched {age} ago"
    )
}

fn over(age: &str) -> String {
    format!(
        "the local copies of the advisory database and of the crate index were fetched {age} ago, and 7 days is the \
         oldest the gate checks against: fetch them with `{FETCH}`"
    )
}

#[test]
fn a_fresh_local_copy_passes_without_a_network_and_says_how_old_it_is() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    fetched(root, START.saturating_sub(Duration::from_hours(3)))?;
    assert_eq!(told(root), pass(&[&aged("3 h")]));
    assert_eq!(heard(|say| checked(&mut traced(), root, START, say)), pass(&[&aged("3 h")]));
    assert!(root.join("traced").is_dir());
    assert_eq!(heard(|say| checked(&mut unknown(), root, START, say)), fail(&[&aged("3 h")]));
    Ok(())
}

#[test]
fn a_copy_older_than_the_bound_fails_naming_its_age_and_the_command_that_fetches_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    fetched(root, START.saturating_sub(OLDEST))?;
    assert_eq!(told(root), pass(&[&aged("7 days")]));
    fetched(root, START.saturating_sub(OLDEST).saturating_sub(Duration::from_secs(1)))?;
    assert_eq!(told(root), fail(&[&over("7 days")]));
    fetched(root, START.saturating_sub(DAY.saturating_mul(9)))?;
    assert_eq!(told(root), fail(&[&over("9 days")]));
    assert_eq!(heard(|say| checked(&mut traced(), root, START, say)), fail(&[&over("9 days")]));
    assert!(!root.join("traced").exists());
    Ok(())
}

#[test]
fn a_copy_dated_after_now_a_missing_and_an_unreadable_one_all_fail() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    assert_eq!(told(root), fail(&[&never()]));
    fetched(root, START)?;
    assert_eq!(told(root), pass(&[&aged("0 s")]));
    fetched(root, START.saturating_add(Duration::from_secs(1)))?;
    let ahead = format!(
        "the advisory database and the crate index are recorded as fetched at a time that has not come yet, so \
         their age is unknown: set the clock right and fetch them with `{FETCH}`"
    );
    assert_eq!(told(root), fail(&[&ahead]));
    let unread = |why: &str| {
        format!("when the advisory database was fetched cannot be read: {why}: fetch it anew with `{FETCH}`")
    };
    put(root, MARK, "yesterday")?;
    assert_eq!(told(root), fail(&[&unread("invalid digit found in string")]));
    std::fs::remove_file(root.join(MARK))?;
    put(root, ".git/sift-advisories/fetched/inside", "a folder where the date should be")?;
    let blocked = failure(std::fs::read_to_string(mark(root)?));
    assert_eq!(told(root), fail(&[&unread(&blocked)]));
    let outside = tempdir()?;
    let why = failure(mark(outside.path()));
    assert!(why.starts_with("git rev-parse "), "{why}");
    assert_eq!(told(outside.path()), fail(&[&unread(&why)]));
    Ok(())
}

#[test]
fn only_a_fetch_of_everything_that_succeeds_dates_the_copy() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    let fetch = |fetches: &mut [std::process::Command]| heard(|say| fetched_anew(fetches, root, START, say));
    assert_eq!(fetch(&mut [unknown(), traced()]), fail(&[UNFETCHED]));
    assert!(!root.join("traced").exists());
    assert_eq!(fetch(&mut [version(), unknown()]), fail(&[UNFETCHED]));
    assert_eq!(told(root), fail(&[&never()]));
    assert_eq!(fetch(&mut [version(), traced()]), pass(&[]));
    assert!(root.join("traced").is_dir());
    assert_eq!(told(root), pass(&[&aged("0 s")]));
    fetched(root, START.saturating_sub(DAY))?;
    assert_eq!(fetch(&mut [version(), unknown()]), fail(&[UNFETCHED]));
    assert_eq!(told(root), pass(&[&aged("24 h")]));
    Ok(())
}

#[test]
fn a_fetch_whose_date_cannot_be_written_fails_with_the_reason() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    put(root, ".git/sift-advisories", "a file where the folder should be")?;
    let why = failure(std::fs::create_dir_all(root.join(".git/sift-advisories")));
    let undated = format!("when the advisory database was fetched cannot be written: {why}");
    assert_eq!(heard(|say| fetched_anew(&mut [version()], root, START, say)), fail(&[&undated]));
    Ok(())
}

#[test]
fn the_step_of_the_dependencies_asks_for_the_age_by_the_clock_of_the_wall_before_it_checks() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    let make = cargo(&["new", "--lib", "--vcs", "none", "--quiet", "traced"], NO_ENVIRONMENT);
    let step = Step { name: "dependencies", check: Check::Dependencies(make) };
    assert_eq!(passed(&step, root), fail(&[&never()]));
    fetched(root, Wall.now().saturating_sub(DAY.saturating_mul(30)))?;
    assert_eq!(passed(&step, root), fail(&[&over("30 days")]));
    assert!(!root.join("traced").exists());
    fetched(root, Wall.now().saturating_sub(DAY.saturating_mul(3)))?;
    assert_eq!(passed(&step, root), pass(&[&aged("3 days")]));
    assert!(root.join("traced").is_dir());
    Ok(())
}

#[test]
fn the_step_of_the_advisories_dates_its_fetch_for_the_step_of_the_dependencies() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    let fetch = |runs: &'static [Run]| passed(&Step { name: "advisories", check: Check::Advisories(runs) }, root);
    assert_eq!(fetch(UNKNOWN), fail(&[UNFETCHED]));
    assert_eq!(told(root), fail(&[&never()]));
    assert_eq!(fetch(VERSION), pass(&[]));
    let checked = Step { name: "dependencies", check: Check::Dependencies(cargo(&["--version"], NO_ENVIRONMENT)) };
    let said = passed(&checked, root);
    assert!(said.green, "{said:?}");
    Ok(())
}
