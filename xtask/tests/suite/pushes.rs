use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::{TempDir, tempdir};
use xtask::commits::REWRITE;
use xtask::private::LISTED;
use xtask::pushes::{self, Judging, LEAKING, MOVED_ON, NO_COMMIT, UNASKED, UNBARRED, UNHEARD_PUSH, told};
use xtask::stamp::{self, Sight};

use crate::{Tested, failure, put};

const SCAN: &str = "!scan() { printf '%s\\n' \"$@\" >> .git/asked; test ! -e .git/leaking; }; scan";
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
    let settings = [
        ("alias.git", SCAN),
        ("alias.stdin", SCAN_OF_TEXT),
        ("core.autocrlf", "false"),
        ("remote.origin.url", ".git/origin"),
    ];
    for (name, value) in settings {
        assert!(crate::git(folder.path()).args(["config", name, value]).status()?.success());
    }
    assert!(crate::git(folder.path()).args(["init", "--quiet", "--bare", ".git/origin"]).status()?.success());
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
    pushes::faults(root, lines, &Judging { scanner, judge: &judge, address: ".git/origin" })
}

fn pushed_to(root: &Path, lines: &str, address: &str) -> Vec<String> {
    let judge = crate::judge();
    pushes::faults(root, lines, &Judging { scanner: "git", judge: &judge, address })
}

pub(super) fn bare(root: &Path, name: &str) -> Tested {
    assert!(crate::git(root).args(["init", "--quiet", "--bare", name]).status()?.success());
    Ok(())
}

fn given(root: &Path, address: &str, to: &str, tip: &str) -> Tested {
    let moved = format!("{tip}:refs/heads/{to}");
    assert!(made(root).args(["push", "--quiet", "--no-verify", address, &moved]).status()?.success());
    Ok(())
}

pub(super) fn scanned(root: &Path) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let place = root.join(".git/asked");
    let asked = if place.exists() { fs::read_to_string(&place)? } else { String::new() };
    put(root, ".git/asked", "")?;
    let lead = "--log-opts=--no-walk=unsorted --text --diff-merges=remerge ";
    let ranges = asked.lines().filter_map(|line| line.strip_prefix(lead));
    Ok(ranges.flat_map(|range| range.split(' ')).map(str::to_owned).collect())
}

pub(super) fn assert_scanned(root: &Path, commits: &[&str]) -> Tested {
    assert_eq!(scanned(root)?, commits);
    Ok(())
}

pub(super) fn configured(root: &Path, name: &str, value: &str) -> Tested {
    assert!(crate::git(root).args(["config", name, value]).status()?.success());
    Ok(())
}

pub(super) fn tracked(root: &Path, name: &str, at: &str) -> Tested {
    assert!(crate::git(root).args(["update-ref", &format!("refs/remotes/{name}"), at]).status()?.success());
    Ok(())
}

pub(super) fn moved_on(address: &Path, from: &str, to: &str) -> Tested {
    let tree = named(address, &format!("{from}:"))?;
    let made = made(address).args(["commit-tree", "-p", from, "-m", "made elsewhere", &tree]).output()?;
    let fresh = String::from_utf8(made.stdout)?;
    assert!(crate::git(address).args(["update-ref", to, fresh.trim()]).status()?.success());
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
    tracked(root, "origin/main", &published)?;
    given(root, ".git/origin", "main", &published)?;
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
    let range = format!("--log-opts=--no-walk=unsorted --text --diff-merges=remerge {tip} {naming}");
    let words = [".", "--no-banner", "--redact", "--verbose", "--ignore-gitleaks-allow", range.as_str()];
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
fn whether_a_tip_needs_the_bar_is_said_by_the_address_and_not_by_a_tracking_name() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "a page")?;
    tracked(root, "origin/main", &tip)?;
    let lines = pushed("refs/heads/main", &tip);
    assert_eq!(pushed_faults(root, &lines, "git"), [format!("refs/heads/main {UNBARRED}")]);
    stamp::stamp(root, &Sight::taken(root, &crate::judge())?)?;
    assert_eq!(pushed_faults(root, &lines, "git"), Vec::<String>::new());
    given(root, ".git/origin", "main", &tip)?;
    put(root, "docs/page.md", "not committed\n")?;
    assert!(crate::git(root).args(["update-ref", "-d", "refs/remotes/origin/main"]).status()?.success());
    assert_eq!(pushed_faults(root, &pushed("refs/heads/copy", &tip), "git"), Vec::<String>::new());
    let gone = format!("(delete) {NOBODY} refs/heads/main {tip}\n");
    assert_eq!(pushed_faults(root, &gone, "git"), Vec::<String>::new());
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
    assert_eq!(pushed_faults(root, &gone, "git"), [format!("refs/heads/main {NO_COMMIT}")]);
    Ok(())
}

#[test]
fn a_commit_that_one_remote_holds_is_read_on_its_way_to_another_that_lacks_it() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    bare(root, ".git/mirror")?;
    bare(root, ".git/fresh")?;
    put(root, "docs/page.md", "one\n")?;
    let published = commit(root, "a page")?;
    given(root, ".git/origin", "main", &published)?;
    put(root, "docs/page.md", "one\nby Hidden Name\n")?;
    let naming = commit(root, "a name")?;
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "no name")?;
    given(root, ".git/mirror", "side", &tip)?;
    tracked(root, "mirror/side", &tip)?;
    let lines = pushed("refs/heads/side", &tip);
    let adds = format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}");
    let refused = [adds, format!("refs/heads/side {UNBARRED}")];
    assert_eq!(pushed_faults(root, &lines, "git"), refused);
    assert_scanned(root, &[&tip, &naming])?;
    assert_eq!(pushed_to(root, &lines, ".git/mirror"), Vec::<String>::new());
    assert_scanned(root, &[])?;
    assert_eq!(pushed_to(root, &pushed("refs/heads/old", &naming), ".git/mirror"), Vec::<String>::new());
    assert_scanned(root, &[])?;
    assert_eq!(pushed_to(root, &lines, ".git/fresh"), refused);
    assert_scanned(root, &[&tip, &naming, &published])
}

#[test]
fn what_an_address_holds_is_what_it_answers_and_what_git_says_the_push_replaces() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\nby Hidden Name\n")?;
    let naming = commit(root, "a name")?;
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "no name")?;
    tracked(root, "origin/main", &tip)?;
    let unbarred = format!("refs/heads/main {UNBARRED}");
    let adds = [format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}"), unbarred.clone()];
    let lines = pushed("refs/heads/main", &tip);
    let over = |replaced: &str| format!("refs/heads/main {tip} refs/heads/main {replaced}\n");
    assert_eq!(pushed_faults(root, &lines, "git"), adds, "a tracking name proves nothing");
    assert_eq!(pushed_faults(root, &over(&naming), "git"), [unbarred]);
    assert_eq!(pushed_faults(root, &over("1234567890123456789012345678901234567890"), "git"), adds);
    given(root, ".git/origin", "main", &tip)?;
    assert_eq!(pushed_faults(root, &lines, "git"), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_push_to_an_address_that_does_not_answer_is_refused_and_a_deletion_asks_nothing_of_it() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let tip = commit(root, "a page")?;
    let lines = pushed("refs/heads/main", &tip);
    let silent = pushed_to(root, &lines, ".git/nowhere");
    assert_eq!(silent.len(), 1);
    let begun =
        format!("what is pushed cannot be read, so it was not checked: {UNASKED}: git ls-remote -- ADDRESS failed: ");
    assert!(silent.iter().all(|fault| fault.starts_with(&begun) && !fault.contains("nowhere")), "{silent:?}");
    let gone = format!("(delete) {NOBODY} refs/heads/main {tip}\n");
    assert_eq!(pushed_to(root, &gone, ".git/nowhere"), Vec::<String>::new());
    Ok(())
}

#[test]
fn of_several_names_pushed_at_once_each_is_read_from_what_the_address_holds() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    let base = commit(root, "a page")?;
    put(root, "docs/page.md", "two\n")?;
    let published = commit(root, "a second page")?;
    given(root, ".git/origin", "main", &published)?;
    assert!(crate::git(root).args(["switch", "--quiet", "--detach", &base]).status()?.success());
    put(root, "docs/page.md", "by Hidden Name\n")?;
    let naming = commit(root, "a name")?;
    tracked(root, "elsewhere/side", &naming)?;
    assert!(crate::git(root).args(["switch", "--quiet", "--detach", &published]).status()?.success());
    tracked(root, "origin/main", &published)?;
    assert!(made(root).args(["tag", "--annotate", "v1", "--message", "a release", &published]).status()?.success());
    let lines = [
        pushed("refs/heads/copy", &published),
        pushed("refs/heads/side", &naming),
        pushed("refs/tags/v1", &named(root, "refs/tags/v1")?),
        format!("(delete) {NOBODY} refs/heads/gone {base}\n"),
    ];
    let adds = format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}");
    assert_eq!(pushed_faults(root, &lines.concat(), "git"), [adds, format!("refs/heads/side {UNBARRED}")]);
    Ok(())
}

struct Fetched {
    folder: TempDir,
    base: String,
}

fn fetched() -> Result<Fetched, Box<dyn std::error::Error>> {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    let base = commit(root, "a page")?;
    given(root, ".git/origin", "main", &base)?;
    given(root, ".git/origin", "held", &base)?;
    tracked(root, "origin/main", &base)?;
    Ok(Fetched { folder, base })
}

#[test]
fn an_address_that_moved_on_is_to_be_fetched_from_before_anything_is_read() -> Tested {
    let Fetched { folder, base } = fetched()?;
    let root = folder.path();
    let next = commit(root, "a second page")?;
    moved_on(&root.join(".git/origin"), "refs/heads/main", "refs/heads/main")?;
    let lines = pushed("refs/heads/next", &next);
    let stale = [format!("refs/heads/main {MOVED_ON}")];
    assert_eq!(pushed_faults(root, &lines, "git"), stale);
    assert_scanned(root, &[])?;
    assert_eq!(pushed_faults(root, &pushed("refs/tags/v1", &base), "git"), Vec::<String>::new(), "nothing leaves");
    configured(root, "remote.origin.pushurl", ".git/origin")?;
    configured(root, "remote.origin.url", ".git/fetched-from")?;
    assert_eq!(pushed_faults(root, &lines, "git"), stale, "a push address counts too");
    assert!(crate::git(root).args(["config", "--unset", "remote.origin.pushurl"]).status()?.success());
    assert_eq!(
        pushed_faults(root, &lines, "git"),
        [format!("refs/heads/next {UNBARRED}")],
        "no remote has the address"
    );
    assert_scanned(root, &[&next])
}

#[test]
fn an_unknown_commit_under_a_name_that_is_not_followed_asks_for_no_fetch() -> Tested {
    let Fetched { folder, .. } = fetched()?;
    let root = folder.path();
    let origin = root.join(".git/origin");
    moved_on(&origin, "refs/heads/main", "refs/pull/1/head")?;
    moved_on(&origin, "refs/heads/main", "refs/heads/other")?;
    moved_on(&origin, "refs/heads/main", "refs/tags/main")?;
    let next = commit(root, "a second page")?;
    assert_eq!(pushed_faults(root, &pushed("refs/heads/next", &next), "git"), [format!("refs/heads/next {UNBARRED}")]);
    assert_scanned(root, &[&next])
}
