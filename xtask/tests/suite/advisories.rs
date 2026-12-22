use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use tempfile::tempdir;
use xtask::advisories::{self, Copy, FETCH, OLDEST, UNFETCHED, checked, copies, fetched_anew, fresh};
use xtask::children::program;

use crate::{START, Tested, fail, failure, heard, pass, put};

const DAY: Duration = Duration::from_hours(24);

fn fetched(copies: &Path, name: &str, before: Duration) -> io::Result<()> {
    let mark = format!("{name}/.git/FETCH_HEAD");
    put(copies, &mark, "0000000000000000000000000000000000000000\tbranch 'main' of https://example.org/advisories\n")?;
    let file = fs::File::options().write(true).open(copies.join(mark))?;
    let at = UNIX_EPOCH.checked_add(START.saturating_sub(before)).ok_or_else(|| io::Error::other("no such time"))?;
    file.set_modified(at)
}

fn told(copies: &Path) -> crate::Heard {
    heard(|say| fresh(copies, START, say))
}

fn version() -> std::process::Command {
    let mut command = program("cargo");
    command.arg("--version");
    command
}

fn traced() -> std::process::Command {
    let mut command = program("cargo");
    command.args(["new", "--lib", "--vcs", "none", "--quiet", "traced"]);
    command
}

#[test]
fn a_fresh_local_copy_passes_without_a_network_and_says_how_old_it_is() -> Tested {
    let folder = tempdir()?;
    let copies = folder.path().join("advisory-dbs");
    fetched(&copies, "advisories-0123456789abcdef", Duration::from_hours(3))?;
    put(&copies, "db.lock", "")?;
    put(&copies, "half-cloned/.git/HEAD", "ref: refs/heads/main\n")?;
    let aged = "the advisories are checked against the local copy of their database, fetched 3 h ago";
    assert_eq!(told(&copies), pass(&[aged]));
    let copy = Copy { copies: &copies, now: START };
    assert_eq!(heard(|say| checked(&copy, &mut traced(), folder.path(), say)), pass(&[aged]));
    assert!(folder.path().join("traced").is_dir());
    let failing =
        heard(|say| checked(&copy, program("cargo").arg("no-such-subcommand-for-the-gate"), folder.path(), say));
    assert_eq!(failing, fail(&[aged]));
    Ok(())
}

#[test]
fn a_copy_older_than_the_bound_fails_naming_its_age_and_the_command_that_fetches_it() -> Tested {
    let folder = tempdir()?;
    let copies = folder.path().join("advisory-dbs");
    fetched(&copies, "advisories-0123456789abcdef", OLDEST)?;
    let at_the_bound = "the advisories are checked against the local copy of their database, fetched 7 days ago";
    assert_eq!(told(&copies), pass(&[at_the_bound]));
    fetched(&copies, "advisories-0123456789abcdef", OLDEST.saturating_add(Duration::from_secs(1)))?;
    let over = format!(
        "the local copy of the advisory database was fetched 7 days ago, and 7 days is the oldest the gate checks \
         against: fetch it with `{FETCH}`"
    );
    assert_eq!(told(&copies), fail(&[over.as_str()]));
    fetched(&copies, "advisories-0123456789abcdef", DAY.saturating_mul(9))?;
    let stale = format!(
        "the local copy of the advisory database was fetched 9 days ago, and 7 days is the oldest the gate checks \
         against: fetch it with `{FETCH}`"
    );
    assert_eq!(told(&copies), fail(&[stale.as_str()]));
    let copy = Copy { copies: &copies, now: START };
    assert_eq!(heard(|say| checked(&copy, &mut traced(), folder.path(), say)), fail(&[stale.as_str()]));
    assert!(!folder.path().join("traced").exists());
    fetched(&copies, "middle-0123456789abcdef", DAY)?;
    for older in ["aged-0", "before-1", "early-2", "north-3", "past-4", "worn-5", "zoned-6"] {
        fetched(&copies, older, DAY.saturating_mul(30))?;
    }
    let newest = "the advisories are checked against the local copy of their database, fetched 24 h ago";
    assert_eq!(told(&copies), pass(&[newest]));
    Ok(())
}

#[test]
fn a_copy_fetched_after_now_counts_as_fresh_and_a_missing_or_unreadable_one_is_named() -> Tested {
    let folder = tempdir()?;
    let copies = folder.path().join("advisory-dbs");
    let shown = copies.display();
    let absent = format!("there is no local copy of the advisory database under {shown}: fetch it with `{FETCH}`");
    assert_eq!(told(&copies), fail(&[absent.as_str()]));
    put(&copies, "db.lock", "")?;
    assert_eq!(told(&copies), fail(&[absent.as_str()]));
    fetched(&copies, "advisories-0123456789abcdef", Duration::ZERO)?;
    let ahead = heard(|say| fresh(&copies, START.saturating_sub(DAY), say));
    assert_eq!(ahead, pass(&["the advisories are checked against the local copy of their database, fetched 0 s ago"]));
    let blocked = folder.path().join("blocked");
    put(folder.path(), "blocked", "a file where the folder should be")?;
    let why = failure(fs::read_dir(&blocked));
    let unread = format!("the local copy of the advisory database under {} cannot be read: {why}", blocked.display());
    assert_eq!(told(&blocked), fail(&[unread.as_str()]));
    Ok(())
}

#[test]
fn the_copies_lie_in_the_home_of_cargo_which_the_environment_names_or_the_users_home_holds() {
    let named = copies(Some(OsString::from("/fictional/cargo")), Some(PathBuf::from("/fictional/home")));
    assert_eq!(named, Path::new("/fictional/cargo").join("advisory-dbs"));
    let homed = copies(None, Some(PathBuf::from("/fictional/home")));
    assert_eq!(homed, Path::new("/fictional/home").join(".cargo").join("advisory-dbs"));
    assert_eq!(copies(None, None), Path::new("advisory-dbs"));
}

#[test]
fn a_fetch_that_fails_says_that_this_is_no_finding_about_a_dependency() -> Tested {
    let folder = tempdir()?;
    assert_eq!(heard(|say| fetched_anew(&mut version(), folder.path(), say)), pass(&[]));
    let failing =
        heard(|say| fetched_anew(program("cargo").arg("no-such-subcommand-for-the-gate"), folder.path(), say));
    assert_eq!(failing, fail(&[UNFETCHED]));
    assert_eq!(
        UNFETCHED,
        "the advisory database could not be fetched, which is no finding about a dependency: when the network cannot \
         be reached, run `cargo xtask gate advisories` again once it can"
    );
    assert_eq!(advisories::FETCH, "cargo xtask gate advisories");
    Ok(())
}

#[test]
fn the_bound_of_the_gate_is_the_one_the_dependency_tool_enforces_by_itself() -> Tested {
    let settings: toml::Value = toml::from_str(&fs::read_to_string(crate::real_root().join("deny.toml"))?)?;
    let enforced = settings.get("advisories").and_then(|table| table.get("maximum-db-staleness"));
    assert_eq!(enforced.and_then(toml::Value::as_str), Some("P7D"));
    assert_eq!(OLDEST, DAY.saturating_mul(7));
    Ok(())
}
