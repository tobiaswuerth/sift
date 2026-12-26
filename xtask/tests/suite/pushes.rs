use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::{TempDir, tempdir};
use xtask::commits::REWRITE;
use xtask::private::LISTED;
use xtask::pushes::{self, Judging, LEAKING, Remote, UNBARRED, UNHEARD_PUSH, told};
use xtask::stamp::{self, Sight};

use crate::{Tested, failure, put};

const SCAN: &str = "!scan() { printf '%s\\n' \"$@\" > .git/asked; test ! -e .git/leaking; }; scan";
const SCAN_OF_TEXT: &str = "!scan() { cat > .git/handed; ! grep -q hidden-key .git/handed; }; scan";
pub(super) const ORIGIN: &str = "https://example.org/one.git";
const MIRROR: &str = "https://example.org/mirror.git";
const NOBODY: &str = "0000000000000000000000000000000000000000";

pub(super) fn made(root: &Path) -> Command {
    let mut command = crate::git(root);
    command.args(["-c", "user.name=Ada", "-c", "user.email=ada@example.org", "-c", "core.hooksPath=none"]);
    command
}

pub(super) fn repository() -> Result<TempDir, Box<dyn std::error::Error>> {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), ".git/info/private", "hidden name\n")?;
    let settings =
        [("alias.git", SCAN), ("alias.stdin", SCAN_OF_TEXT), ("core.autocrlf", "false"), ("remote.origin.url", ORIGIN)];
    for (name, value) in settings {
        assert!(crate::git(folder.path()).args(["config", name, value]).status()?.success());
    }
    Ok(folder)
}

pub(super) fn named(root: &Path, name: &str) -> Result<String, Box<dyn std::error::Error>> {
    let told = crate::git(root).args(["rev-parse", name]).output()?;
    Ok(String::from_utf8_lossy(&told.stdout).trim().to_owned())
}

pub(super) fn commit(root: &Path, message: &str) -> Result<String, Box<dyn std::error::Error>> {
    assert!(crate::git(root).args(["add", "--all", "."]).status()?.success());
    assert!(made(root).args(["commit", "--quiet", "--allow-empty", "--message", message]).status()?.success());
    named(root, "HEAD")
}

pub(super) fn pushed(name: &str, tip: &str) -> String {
    format!("{name} {tip} {name} {NOBODY}\n")
}

pub(super) fn pushed_faults(root: &Path, lines: &str, scanner: &str) -> Vec<String> {
    let judge = crate::judge();
    let remote = Remote { name: "origin", address: ORIGIN };
    pushes::faults(root, lines, &Judging { scanner, judge: &judge, remote })
}

fn pushed_to(root: &Path, lines: &str, remote: Remote<'_>) -> Vec<String> {
    let judge = crate::judge();
    pushes::faults(root, lines, &Judging { scanner: "git", judge: &judge, remote })
}

fn configured(root: &Path, name: &str, value: &str) -> Tested {
    assert!(crate::git(root).args(["config", name, value]).status()?.success());
    Ok(())
}

fn tracked(root: &Path, name: &str, at: &str) -> Tested {
    assert!(crate::git(root).args(["update-ref", &format!("refs/remotes/{name}"), at]).status()?.success());
    Ok(())
}

#[test]
fn what_git_tells_the_hook_is_read_line_by_line_and_a_deletion_sends_nothing() -> Tested {
    let lines = format!("refs/heads/a 12ab refs/heads/a {NOBODY}\n\nrefs/heads/gone {NOBODY} refs/heads/gone 99aa\n");
    let read: Vec<_> = told(&lines).into_iter().flatten().map(|one| format!("{} {}", one.name, one.tip)).collect();
    assert_eq!(read, ["refs/heads/a 12ab"]);
    assert_eq!(told("three words only").map(|heard| heard.len()), None);
    let folder = repository()?;
    assert_eq!(pushed_faults(folder.path(), "one two", "git"), [UNHEARD_PUSH]);
    assert_eq!(pushed_faults(folder.path(), &pushed("refs/heads/gone", NOBODY), "git"), Vec::<String>::new());
    assert_eq!(pushed_faults(folder.path(), "", "git"), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_push_is_judged_by_the_commits_that_leave_whatever_is_checked_out() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    let published = commit(root, "a page")?;
    assert!(crate::git(root).args(["update-ref", "refs/remotes/origin/main", "HEAD"]).status()?.success());
    assert!(crate::git(root).args(["switch", "--quiet", "--create", "beside"]).status()?.success());
    put(root, "docs/page.md", "one\nby Hidden Name\n")?;
    let naming = commit(root, "a name")?;
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "no name")?;
    assert!(crate::git(root).args(["switch", "--quiet", "--detach", &published]).status()?.success());
    let adds = format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}");
    let found = pushed_faults(root, &pushed("refs/heads/beside", &tip), "git");
    assert_eq!(found, [adds, format!("refs/heads/beside {UNBARRED}")]);
    let asked = fs::read_to_string(root.join(".git/asked"))?;
    let range = format!("--log-opts=--full-history --text --diff-merges=remerge {tip} --not --remotes=origin");
    let words = [".", "--no-banner", "--redact", "--ignore-gitleaks-allow", range.as_str()];
    assert_eq!(asked.lines().collect::<Vec<_>>(), words);
    assert_eq!(pushed_faults(root, &pushed("refs/heads/main", &published), "git"), Vec::<String>::new());
    put(root, ".git/info/private", "")?;
    assert_eq!(pushed_faults(root, &pushed("refs/heads/beside", &tip), "git"), [xtask::private::MISSING]);
    Ok(())
}

#[test]
fn a_tip_that_no_remote_has_leaves_only_from_a_checkout_that_passed_the_bar() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "a page")?;
    let lines = pushed("refs/heads/main", &tip);
    let unbarred = [format!("refs/heads/main {UNBARRED}")];
    assert_eq!(pushed_faults(root, &lines, "git"), unbarred);
    stamp::stamp(root, &Sight::taken(root, &crate::judge())?)?;
    assert_eq!(pushed_faults(root, &lines, "git"), Vec::<String>::new());
    put(root, "docs/new.md", "not committed\n")?;
    let untracked = format!("docs/new.md {}", xtask::staged::UNTRACKED);
    assert_eq!(pushed_faults(root, &lines, "git"), [unbarred[0].clone(), untracked]);
    fs::remove_file(root.join("docs/new.md"))?;
    assert!(made(root).args(["notes", "add", "--message", "a note"]).status()?.success());
    let notes = pushed("refs/notes/commits", &named(root, "refs/notes/commits")?);
    assert_eq!(pushed_faults(root, &format!("{lines}{notes}"), "git"), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_push_that_the_scan_does_not_pass_or_whose_commits_cannot_be_read_is_refused() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "a page")?;
    let lines = pushed("refs/heads/main", &tip);
    stamp::stamp(root, &Sight::taken(root, &crate::judge())?)?;
    put(root, ".git/leaking", "")?;
    assert_eq!(pushed_faults(root, &lines, "git"), [LEAKING]);
    let absent = "no-such-scanner-for-the-gate";
    let why = failure(Command::new(absent).status());
    assert_eq!(pushed_faults(root, &lines, absent), [format!("{absent} did not start: {why}")]);
    fs::remove_file(root.join(".git/leaking"))?;
    let gone = pushed("refs/heads/main", "1234567890123456789012345678901234567890");
    let unread = pushed_faults(root, &gone, "git");
    let begun: Vec<&str> = unread.iter().filter_map(|fault| fault.split(':').next()).collect();
    let unchecked = "what is pushed cannot be read, so it was not checked";
    assert_eq!(begun, ["the commits that are not published cannot be read", unchecked, unchecked]);
    Ok(())
}

#[test]
fn a_commit_that_one_remote_holds_is_read_on_its_way_to_another_that_lacks_it() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    configured(root, "remote.mirror.url", MIRROR)?;
    put(root, "docs/page.md", "one\n")?;
    tracked(root, "origin/main", &commit(root, "a page")?)?;
    put(root, "docs/page.md", "one\nby Hidden Name\n")?;
    let naming = commit(root, "a name")?;
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "no name")?;
    tracked(root, "mirror/side", &tip)?;
    let lines = pushed("refs/heads/side", &tip);
    let adds = format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}");
    assert_eq!(pushed_faults(root, &lines, "git"), std::slice::from_ref(&adds));
    assert_eq!(pushed_to(root, &lines, Remote { name: "mirror", address: MIRROR }), Vec::<String>::new());
    configured(root, "remote.fresh.url", "https://example.org/fresh.git")?;
    let fresh = Remote { name: "fresh", address: "https://example.org/fresh.git" };
    assert_eq!(pushed_to(root, &lines, fresh), [adds]);
    let asked = fs::read_to_string(root.join(".git/asked"))?;
    let range = format!("--log-opts=--full-history --text --diff-merges=remerge {tip} --not --remotes=fresh");
    assert_eq!(asked.lines().last(), Some(range.as_str()));
    Ok(())
}

#[test]
fn what_an_address_holds_is_known_from_its_own_remote_and_from_what_git_says_the_push_replaces() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\nby Hidden Name\n")?;
    let naming = commit(root, "a name")?;
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "no name")?;
    tracked(root, "origin/main", &tip)?;
    let adds = [format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}")];
    let lines = pushed("refs/heads/main", &tip);
    let over = |replaced: &str| format!("refs/heads/main {tip} refs/heads/main {replaced}\n");
    let elsewhere = || Remote { name: "origin", address: MIRROR };
    let unnamed = || Remote { name: MIRROR, address: MIRROR };
    assert_eq!(pushed_faults(root, &lines, "git"), Vec::<String>::new());
    assert_eq!(pushed_to(root, &lines, elsewhere()), adds);
    assert_eq!(pushed_to(root, &lines, unnamed()), adds);
    assert_eq!(pushed_to(root, &over(&naming), unnamed()), Vec::<String>::new());
    assert_eq!(pushed_to(root, &over("1234567890123456789012345678901234567890"), unnamed()), adds);
    configured(root, "remote.two words.url", MIRROR)?;
    assert_eq!(pushed_to(root, &lines, Remote { name: "two words", address: MIRROR }), adds);
    let asked = fs::read_to_string(root.join(".git/asked"))?;
    let range = format!("--log-opts=--full-history --text --diff-merges=remerge {tip} --not");
    assert_eq!(asked.lines().last(), Some(range.as_str()));
    Ok(())
}

#[test]
fn a_push_through_the_hook_stops_what_only_a_mirror_holds_and_lets_go_what_the_remote_has() -> Tested {
    let folder = tempdir()?;
    let root = folder.path().join("work");
    fs::create_dir(&root)?;
    crate::repository(&root)?;
    put(&root, ".git/info/private", "hidden name\n")?;
    let program = env!("CARGO_BIN_EXE_xtask").replace('\\', "/");
    put(folder.path(), "hooks/pre-push", &format!("#!/bin/sh\nexec '{program}' pushed \"$1\" \"$2\"\n"))?;
    configured(&root, "alias.ready", "!chmod +x ../hooks/pre-push")?;
    assert!(crate::git(&root).arg("ready").status()?.success());
    put(&root, "xtask/Cargo.toml", "")?;
    crate::aged(&root.join("xtask/Cargo.toml"))?;
    for name in ["origin", "mirror"] {
        assert!(crate::git(folder.path()).args(["init", "--quiet", "--bare", name]).status()?.success());
        assert!(crate::git(&root).args(["remote", "add", name]).arg(folder.path().join(name)).status()?.success());
    }
    put(&root, "docs/page.md", "by Hidden Name\n")?;
    let naming = commit(&root, "a name")?;
    put(&root, "docs/page.md", "by nobody\n")?;
    let tip = commit(&root, "no name")?;
    let through = |remote: &str, hooks: &str, to: &str| {
        let hooks = format!("core.hooksPath={hooks}");
        crate::git(&root).args(["-c", &hooks, "push", remote, &format!("{tip}:refs/heads/{to}")]).output()
    };
    assert!(through("mirror", "none", "side")?.status.success());
    let refused = through("origin", "../hooks", "copied")?;
    let said = String::from_utf8_lossy(&[refused.stdout, refused.stderr].concat()).into_owned();
    let adds = format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}");
    assert!(said.lines().any(|line| line == adds), "{said}");
    assert!(!refused.status.success());
    assert!(!folder.path().join("origin/refs/heads/copied").exists());
    let known = through("mirror", "../hooks", "copied")?;
    let answer = String::from_utf8_lossy(&[known.stdout, known.stderr].concat()).into_owned();
    assert_eq!(known.status.success(), crate::private::unscanned().is_none(), "{answer}");
    Ok(())
}
