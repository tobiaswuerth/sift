use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::{TempDir, tempdir};
use xtask::commits::REWRITE;
use xtask::private::LISTED;
use xtask::pushes::{self, Judging, LEAKING, UNBARRED, UNHEARD_PUSH, told};
use xtask::stamp::{self, Sight};

use crate::{Tested, failure, put};

const SCAN: &str = "!scan() { printf '%s\\n' \"$@\" > .git/asked; test ! -e .git/leaking; }; scan";
const SCAN_OF_TEXT: &str = "!scan() { cat > .git/handed; ! grep -q hidden-key .git/handed; }; scan";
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
    for (name, scan) in [("alias.git", SCAN), ("alias.stdin", SCAN_OF_TEXT), ("core.autocrlf", "false")] {
        assert!(crate::git(folder.path()).args(["config", name, scan]).status()?.success());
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
    pushes::faults(root, lines, &Judging { scanner, judge: &judge })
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
    let range = format!("--log-opts=--full-history --text --diff-merges=remerge {tip} --not --remotes");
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
