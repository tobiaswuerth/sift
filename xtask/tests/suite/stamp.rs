use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use tempfile::tempdir;
use xtask::commands::run;
use xtask::processes::Run;
use xtask::stamp::{self, Sight, UNSEEN};
use xtask::steps::{BAR, Check, Gate, STEPS, Step};
use xtask::turns::Clock;

use crate::seal::gate_files;
use crate::{Heard, Tested, Ticking, failure, heard, pass, put};

const VERSION: Run = Run::plain("cargo", &["--version"]);
const UNKNOWN: Run = Run::plain("cargo", &["no-such-subcommand-for-the-gate"]);
const MAKES: Run = Run::plain("cargo", &["new", "--lib", "--vcs", "none", "--quiet", "traced"]);

fn stamped_now(root: &Path) -> io::Result<()> {
    stamp::stamp(root, &Sight::taken(root, &crate::judge())?)
}

const fn command(name: &'static str, run: Run) -> Step {
    Step { name, check: Check::Command(run) }
}

fn barred(root: &Path, steps: &[Step], clock: &dyn Clock) -> Heard {
    let plan = Gate { full: &[], bar: steps, clock };
    heard(|say| run(&["bar".to_owned()], root, &plan, say))
}

#[test]
fn a_tree_is_stamped_once_and_any_change_to_a_tracked_file_invalidates_the_stamp() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    gate_files(folder.path())?;
    assert!(!stamp::stamped(folder.path(), &crate::judge()));
    stamped_now(folder.path())?;
    assert!(stamp::stamped(folder.path(), &crate::judge()));
    for (path, text) in [
        ("xtask/src/lib.rs", "fn b() {}\n"),
        ("crates/one/src/lib.rs", "changed"),
        ("docs/new.md", "a new file"),
        ("proof/ledger/one.txt", "a line"),
        ("Cargo.lock", "lock"),
        ("README.md", "text"),
    ] {
        stamped_now(folder.path())?;
        put(folder.path(), path, text)?;
        assert!(!stamp::stamped(folder.path(), &crate::judge()), "{path}");
    }
    stamped_now(folder.path())?;
    put(folder.path(), "target/other", "ignored")?;
    assert!(stamp::stamped(folder.path(), &crate::judge()));
    fs::remove_file(folder.path().join("README.md"))?;
    assert!(!stamp::stamped(folder.path(), &crate::judge()));
    Ok(())
}

#[test]
fn the_stamp_counts_every_file_git_sees_and_the_private_list_but_not_build_output() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    gate_files(root)?;
    stamped_now(root)?;
    put(root, "notes.toml", "a new file at the root")?;
    assert!(!stamp::stamped(root, &crate::judge()));
    stamped_now(root)?;
    put(root, ".git/info/private", "fictional-word\n")?;
    assert!(!stamp::stamped(root, &crate::judge()));
    stamped_now(root)?;
    put(root, "target/debug/built", "output")?;
    assert!(stamp::stamped(root, &crate::judge()));
    Ok(())
}

#[test]
fn staging_a_file_voids_the_stamp_though_no_file_of_the_tree_changed() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    gate_files(root)?;
    stamped_now(root)?;
    assert!(stamp::stamped(root, &crate::judge()));
    xtask::files::git(root, &["add", "AGENTS.md"])?;
    assert!(!stamp::stamped(root, &crate::judge()));
    Ok(())
}

#[test]
fn the_stamp_lies_in_the_git_folder_of_its_own_checkout_and_not_in_the_build_output() -> Tested {
    let folder = tempdir()?;
    let root = folder.path().join("first");
    let other = folder.path().join("second");
    fs::create_dir(&root)?;
    crate::repository(&root)?;
    put(&root, "AGENTS.md", "a")?;
    xtask::files::git(&root, &["add", "--all"])?;
    let known = ["-c", "user.name=nobody", "-c", "user.email=nobody@example.org", "-c", "commit.gpgsign=false"];
    xtask::files::git(&root, &[&known[..], &["commit", "--quiet", "--message", "one"]].concat())?;
    let place = other.to_string_lossy().into_owned();
    xtask::files::git(&root, &["worktree", "add", "--quiet", "--detach", &place])?;
    stamped_now(&other)?;
    assert!(stamp::stamped(&other, &crate::judge()));
    assert!(!stamp::stamped(&root, &crate::judge()));
    assert!(!other.join("target").exists());
    let entries: Vec<_> = fs::read_dir(root.join(".git/worktrees"))?.collect::<Result<_, _>>()?;
    let held: Vec<bool> = entries.iter().map(|entry| entry.path().join("sift-stamp").is_file()).collect();
    assert_eq!(held, [true]);
    Ok(())
}

#[test]
fn a_stamp_that_cannot_be_written_is_an_error() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let blocking = root.join(".git/sift-stamp.writing");
    fs::create_dir(&blocking)?;
    assert_eq!(failure(stamped_now(root)), failure(fs::File::create(&blocking)));
    assert!(!stamp::stamped(root, &crate::judge()));
    Ok(())
}

#[test]
fn what_changed_between_two_looks_is_named_a_file_written_anew_with_the_same_text_too() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    for path in ["docs/a.md", "docs/b.md", "docs/c.md", "docs/d.md"] {
        put(root, path, "text")?;
    }
    let before = Sight::taken(root, &crate::judge())?;
    assert_eq!(Sight::taken(root, &crate::judge())?.since(&before), Vec::<String>::new());
    put(root, "docs/b.md", "other text")?;
    fs::remove_file(root.join("docs/c.md"))?;
    let anew = fs::File::options().write(true).open(root.join("docs/d.md"))?;
    let first = anew.metadata()?.modified()?;
    anew.set_modified(first.checked_add(Duration::from_mins(1)).unwrap_or(first))?;
    drop(anew);
    put(root, "docs/e.md", "a new file")?;
    let after = Sight::taken(root, &crate::judge())?;
    assert_eq!(after.since(&before), ["docs/b.md", "docs/c.md", "docs/d.md", "docs/e.md"]);
    xtask::files::git(root, &["add", "docs/a.md"])?;
    assert_eq!(Sight::taken(root, &crate::judge())?.since(&after), [UNSEEN]);
    Ok(())
}

#[test]
fn a_bar_whose_tree_changed_while_it_ran_fails_and_stamps_nothing() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "AGENTS.md", "a")?;
    let steps = [command("format", VERSION), command("makes", MAKES)];
    let judged = barred(root, &steps, &Ticking::started());
    let changed = "the tree changed while the bar ran, so what it checked is not what lies here now: let the tree rest \
                   and run the bar again. Changed: traced/Cargo.toml and 1 more";
    assert_eq!(judged, crate::fail(&["pass format", "pass makes", changed]));
    assert!(!stamp::stamped(root, &crate::judge()));
    Ok(())
}

#[test]
fn a_bar_outside_a_repository_fails_before_its_steps_since_nobody_could_tell_what_it_checked() -> Tested {
    let folder = tempdir()?;
    let judged = barred(folder.path(), &[command("makes", MAKES)], &Ticking::started());
    assert!(!judged.green);
    assert_eq!(judged.said.len(), 1, "{judged:?}");
    let begun = "the tree cannot be read, so nobody could tell what the bar checked: git ls-files";
    assert!(judged.said.first().is_some_and(|said| said.starts_with(begun)), "{judged:?}");
    assert!(!folder.path().join("traced").exists());
    Ok(())
}

struct Editing<'a> {
    root: &'a Path,
    written: &'a str,
    lock: RefCell<Option<fs::File>>,
    failed: RefCell<String>,
}

impl Clock for Editing<'_> {
    fn now(&self) -> Duration {
        Duration::from_hours(500_000)
    }

    fn rest(&self, _span: Duration) {
        drop(self.lock.borrow_mut().take());
        self.failed.replace(failure(put(self.root, self.written, "written during the wait")));
    }
}

#[test]
fn an_edit_while_the_bar_waits_for_its_turn_is_part_of_the_tree_it_checks() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "AGENTS.md", "a")?;
    put(root, ".git/sift-turn/lock", "")?;
    let lock = fs::File::options().write(true).open(root.join(".git/sift-turn/lock"))?;
    lock.try_lock()?;
    let written = "docs/page.md";
    let clock = Editing { root, written, lock: RefCell::new(Some(lock)), failed: RefCell::new(String::new()) };
    let judged = barred(root, &[Step { name: "tests", check: Check::Build(VERSION) }], &clock);
    assert_eq!((judged.green, judged.said.last().map(String::as_str)), (true, Some("pass tests")));
    assert_eq!((clock.failed.into_inner(), root.join("docs/page.md").is_file()), (String::new(), true));
    assert!(stamp::stamped(root, &crate::judge()));
    Ok(())
}

#[test]
fn a_source_of_the_gate_tool_written_while_the_bar_waits_makes_the_tool_too_old_to_judge() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "AGENTS.md", "a")?;
    put(root, ".git/sift-turn/lock", "")?;
    let lock = fs::File::options().write(true).open(root.join(".git/sift-turn/lock"))?;
    lock.try_lock()?;
    let written = "xtask/src/late.rs";
    let clock = Editing { root, written, lock: RefCell::new(Some(lock)), failed: RefCell::new(String::new()) };
    let judged = barred(root, &[Step { name: "tests", check: Check::Build(VERSION) }], &clock);
    let outdated = format!("{written} {}", xtask::posted::OUTDATED);
    assert_eq!((judged.green, judged.said.last().map(String::as_str)), (false, Some(outdated.as_str())));
    assert_eq!((clock.failed.into_inner(), stamp::stamped(root, &crate::judge())), (String::new(), false));
    Ok(())
}

#[test]
fn a_source_of_the_gate_tool_written_while_a_run_waits_stops_a_gate_and_a_proof_alike() -> Tested {
    for words in [&["gate"][..], &["prove", "crates/one"]] {
        let folder = tempdir()?;
        let root = folder.path();
        crate::repository(root)?;
        put(root, "crates/one/src/lib.rs", "fn alpha() {}\n")?;
        put(root, ".git/sift-turn/lock", "")?;
        let lock = fs::File::options().write(true).open(root.join(".git/sift-turn/lock"))?;
        lock.try_lock()?;
        let written = "xtask/src/late.rs";
        let clock = Editing { root, written, lock: RefCell::new(Some(lock)), failed: RefCell::new(String::new()) };
        let steps = [Step { name: "tests", check: Check::Build(VERSION) }];
        let plan = Gate { full: &steps, bar: &[], clock: &clock };
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        let judged = heard(|say| run(&words, root, &plan, say));
        let outdated = format!("{written} {}", xtask::posted::OUTDATED);
        assert_eq!((judged.green, judged.said.last(), judged.said.len()), (false, Some(&outdated), 2));
        assert_eq!(clock.failed.into_inner(), "");
    }
    Ok(())
}

#[test]
fn a_stamped_tree_still_runs_the_steps_that_look_beyond_it_and_fails_with_them() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "AGENTS.md", "a")?;
    let first = [command("format", VERSION), command("history", VERSION)];
    assert_eq!(barred(root, &first, &Ticking::started()), pass(&["pass format", "pass history"]));
    let already = "pass bar: this tree passed it already";
    assert_eq!(barred(root, &first, &Ticking::started()), pass(&["pass history", already]));
    let found = [command("format", VERSION), command("history", UNKNOWN)];
    assert_eq!(barred(root, &found, &Ticking::started()), crate::fail(&["FAIL history"]));
    assert_eq!(barred(root, &first, &Ticking::started()), pass(&["pass history", already]));
    Ok(())
}

#[test]
fn the_steps_that_look_beyond_the_tree_are_the_machine_the_advisories_the_commits_and_what_is_staged() {
    let beyond = |steps: &[Step]| -> Vec<&str> {
        steps.iter().filter(|step| step.looks_beyond_the_tree()).map(|step| step.name).collect()
    };
    assert_eq!(beyond(BAR), ["tools", "guard", "dependencies", "history", "private", "staged", "staged-secrets"]);
    assert_eq!(beyond(STEPS), ["tools", "dependencies", "history", "private"]);
}

#[test]
fn a_stamp_counts_only_for_the_build_of_the_gate_tool_that_judged_the_tree() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    gate_files(root)?;
    let tools = tempdir()?;
    let [one, other, gone] = ["one", "other", "gone"].map(|name| tools.path().join(name));
    fs::write(&one, "a gate tool")?;
    fs::write(&other, "another gate tool")?;
    crate::aged(&one)?;
    crate::aged(&other)?;
    assert_eq!(stamp::judging(&other)?, format!("17 {}", crate::LONG_AGO.as_nanos()));
    let judged_by = |program: &Path| stamp::judging(program).is_ok_and(|judge| stamp::stamped(root, &judge));
    stamp::stamp(root, &Sight::taken(root, &stamp::judging(&one)?)?)?;
    assert_eq!([&one, &other, &gone].map(|program| judged_by(program)), [true, false, false]);
    crate::built_later(&one)?;
    assert!(!judged_by(&one));
    crate::aged(&one)?;
    assert!(judged_by(&one));
    fs::write(&one, "the gate tool, built anew")?;
    crate::aged(&one)?;
    assert!(!judged_by(&one));
    assert_eq!(failure(stamp::judging(&gone)), failure(fs::metadata(&gone)));
    Ok(())
}
