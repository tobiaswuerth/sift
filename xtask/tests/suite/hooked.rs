use std::fs;
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use xtask::commits::REWRITE;
use xtask::private::LISTED;
use xtask::pushes::MOVED_ON;

use crate::pushes::{bare, commit, configured, moved_on};
use crate::{Tested, put};

fn hooked(folder: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let root = folder.join("work");
    fs::create_dir(&root)?;
    crate::repository(&root)?;
    put(&root, ".git/info/private", "hidden name\n")?;
    let program = env!("CARGO_BIN_EXE_xtask").replace('\\', "/");
    put(folder, "hooks/pre-push", &format!("#!/bin/sh\nexec '{program}' pushed \"$1\" \"$2\"\n"))?;
    configured(&root, "alias.ready", "!chmod +x ../hooks/pre-push")?;
    assert!(crate::git(&root).arg("ready").status()?.success());
    put(&root, "xtask/Cargo.toml", "")?;
    crate::aged(&root.join("xtask/Cargo.toml"))?;
    for name in ["origin", "mirror"] {
        bare(folder, name)?;
        assert!(crate::git(&root).args(["remote", "add", name]).arg(folder.join(name)).status()?.success());
    }
    Ok(root)
}

struct Went {
    passed: bool,
    said: String,
}

fn through(root: &Path, remote: &str, hooks: &str, moved: &str) -> std::io::Result<Went> {
    let hooks = format!("core.hooksPath={hooks}");
    let done = crate::git(root).args(["-c", &hooks, "push", remote, moved]).output()?;
    let said = String::from_utf8_lossy(&[done.stdout, done.stderr].concat()).into_owned();
    Ok(Went { passed: done.status.success(), said })
}

struct Copied {
    adds: String,
    moved: String,
}

fn copied(root: &Path) -> Result<Copied, Box<dyn std::error::Error>> {
    put(root, "docs/page.md", "by Hidden Name\n")?;
    let naming = commit(root, "a name")?;
    put(root, "docs/page.md", "by nobody\n")?;
    let moved = format!("{}:refs/heads/copied", commit(root, "no name")?);
    assert!(through(root, "mirror", "none", &moved.replace("copied", "side"))?.passed);
    Ok(Copied { adds: format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}"), moved })
}

fn assert_let_go(went: &Went) {
    assert_eq!(went.passed, crate::private::unscanned().is_none(), "{}", went.said);
}

fn assert_stopped(folder: &Path, went: &Went, adds: &str) {
    assert!(went.said.lines().any(|line| line == adds), "{}", went.said);
    assert!(!went.passed);
    assert!(!folder.join("origin/refs/heads/copied").exists());
}

#[test]
fn a_push_through_the_hook_stops_what_only_a_mirror_holds() -> Tested {
    let folder = tempdir()?;
    let root = hooked(folder.path())?;
    let Copied { adds, moved } = copied(&root)?;
    assert_stopped(folder.path(), &through(&root, "origin", "../hooks", &moved)?, &adds);
    Ok(())
}

#[test]
fn a_push_through_the_hook_lets_go_what_the_remote_has() -> Tested {
    let folder = tempdir()?;
    let root = hooked(folder.path())?;
    let Copied { moved, .. } = copied(&root)?;
    assert_let_go(&through(&root, "mirror", "../hooks", &moved)?);
    Ok(())
}

#[test]
fn a_push_through_the_hook_to_a_push_address_of_its_own_is_judged_by_that_address() -> Tested {
    let folder = tempdir()?;
    let root = hooked(folder.path())?;
    let Copied { moved, .. } = copied(&root)?;
    configured(&root, "remote.origin.pushurl", &folder.path().join("mirror").to_string_lossy())?;
    assert_let_go(&through(&root, "origin", "../hooks", &moved)?);
    Ok(())
}

#[test]
fn a_push_through_the_hook_to_a_remote_whose_address_was_changed_is_judged_by_the_new_one() -> Tested {
    let folder = tempdir()?;
    let root = hooked(folder.path())?;
    let Copied { adds, moved } = copied(&root)?;
    configured(&root, "remote.mirror.url", &folder.path().join("origin").to_string_lossy())?;
    assert_stopped(folder.path(), &through(&root, "mirror", "../hooks", &moved)?, &adds);
    Ok(())
}

#[test]
fn a_push_through_the_hook_to_an_address_that_moved_on_asks_for_a_fetch_and_passes_after_it() -> Tested {
    let folder = tempdir()?;
    let root = hooked(folder.path())?;
    let Copied { moved, .. } = copied(&root)?;
    moved_on(&folder.path().join("mirror"), "refs/heads/side", "refs/heads/side")?;
    let refused = through(&root, "mirror", "../hooks", &moved)?;
    let says: Vec<&str> = refused.said.lines().filter(|line| line.starts_with("refs/")).collect();
    assert_eq!(
        (refused.passed, says),
        (false, vec![format!("refs/heads/side {MOVED_ON}").as_str()]),
        "{}",
        refused.said
    );
    assert!(crate::git(&root).args(["fetch", "--quiet", "mirror"]).status()?.success());
    assert_let_go(&through(&root, "mirror", "../hooks", &moved)?);
    Ok(())
}
