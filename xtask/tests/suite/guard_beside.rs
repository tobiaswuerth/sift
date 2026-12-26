use std::fs;
use std::io;
use std::path::Path;

use xtask::credits::MOST_REVIEWED;
use xtask::events::UNLOOKED;
use xtask::guard::Answer;
use xtask::guard_folder::{BUSY, MOMENT};
use xtask::holds::whole;
use xtask::looks::REVIEWERS_TIME;
use xtask::recording::{self, UNCREDITED};
use xtask::turns::Clock;

use crate::guard_after::{Act, PROGRAM, Repository, changed, tracked};
use crate::{Tested, heard, pass, put};

#[test]
fn what_the_reviewer_changes_beside_a_call_blames_nobody_and_what_is_changed_again_does() -> Tested {
    let own = Repository::new()?;
    assert_eq!((own.begun("a", "1"), own.begun("b", "2")), (Answer::Passed, Answer::Passed));
    let act = || {
        own.put("one/AGENTS.md", "by the reviewer")?;
        own.put("lane/hooks/new", "by the reviewer")?;
        fs::remove_file(own.path("one/proof/seal"))
    };
    assert_eq!(own.reviewed("3", act)?, Answer::Passed);
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    own.put("one/AGENTS.md", "by the agent")?;
    assert_eq!(own.ended("b", "2"), changed(&own.place("one/AGENTS.md")));
    Ok(())
}

#[test]
fn a_file_brought_back_to_what_the_reviewer_had_before_is_a_change() -> Tested {
    let own = Repository::new()?;
    for (id, text) in [("1", "one"), ("2", "two")] {
        assert_eq!(own.reviewed(id, || own.put("one/AGENTS.md", text))?, Answer::Passed);
    }
    assert_eq!(own.begun("a", "3"), Answer::Passed);
    own.put("one/AGENTS.md", "one")?;
    assert_eq!(own.ended("a", "3"), changed(&own.place("one/AGENTS.md")));
    Ok(())
}

#[test]
fn a_call_of_the_reviewer_that_still_runs_is_waited_for_and_not_for_ever() -> Tested {
    let own = Repository::new()?;
    let reviewed = own.path(".git/sift-guard/reviewed");
    let calls = own.path(".git/sift-guard/calls");
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    assert_eq!(own.ran(None, "2", "PreToolUse", "ls"), Answer::Passed);
    own.put("one/AGENTS.md", "by the reviewer")?;
    let credit = format!("{} {}\0", xtask::seal::hashed(b"by the reviewer"), own.place("one/AGENTS.md"));
    *own.clock.act.borrow_mut() = Some(Box::new(move || {
        fs::write(reviewed, credit)?;
        fs::remove_dir_all(calls)
    }));
    let since = own.clock.now();
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    assert_eq!(own.clock.now().saturating_sub(since), xtask::guard_folder::MOMENT);
    assert_eq!((own.begun("a", "3"), own.ran(None, "4", "PreToolUse", "ls")), (Answer::Passed, Answer::Passed));
    own.put("one/AGENTS.md", "by the agent")?;
    let again = own.clock.now();
    assert_eq!(own.ended("a", "3"), changed(&own.place("one/AGENTS.md")));
    assert_eq!(own.clock.now().saturating_sub(again), REVIEWERS_TIME);
    Ok(())
}

#[test]
fn a_worktree_that_is_made_or_taken_away_meanwhile_blames_nobody() -> Tested {
    let own = Repository::new()?;
    let index = own.path(".git/worktrees/lane/index");
    fs::remove_file(&index)?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("lane/xtask/src/b.rs", "checked out")?;
    own.put(".git/worktrees/lane/index", "")?;
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    own.put("one/.claude/settings.local.json", "{}")?;
    assert_eq!(own.begun("a", "2"), Answer::Passed);
    own.put("lane/.claude/settings.local.json", "{}")?;
    assert_eq!(own.ended("a", "2"), Answer::Passed);
    assert_eq!((own.begun("a", "3"), own.begun("b", "4")), (Answer::Passed, Answer::Passed));
    fs::remove_file(own.path("lane/.git"))?;
    fs::remove_file(own.path("lane/AGENTS.md"))?;
    let registered = own.path(".git/worktrees/lane");
    *own.clock.act.borrow_mut() = Some(Box::new(move || fs::remove_dir_all(registered)));
    assert_eq!(own.ended("a", "3"), Answer::Passed);
    assert_eq!(own.ended("b", "4"), Answer::Passed);
    Ok(())
}

#[test]
fn a_copy_of_another_text_into_a_worktree_is_a_change() -> Tested {
    let own = Repository::new()?;
    own.put("one/.claude/settings.local.json", "{}")?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("lane/.claude/settings.local.json", "{ }")?;
    assert_eq!(own.ended("a", "1"), changed(&own.place("lane/.claude/settings.local.json")));
    assert_eq!(own.begun("b", "2"), Answer::Passed);
    own.put("lane/AGENTS.md", "the first text of AGENTS.md in one\n")?;
    assert_eq!(own.ended("b", "2"), changed(&own.place("lane/AGENTS.md")));
    Ok(())
}

#[test]
fn what_the_gate_tool_records_under_proof_is_the_reviewers_and_nothing_else_is() -> Tested {
    let own = Repository::new()?;
    assert_eq!((own.begun("a", "1"), own.begun("b", "2")), (Answer::Passed, Answer::Passed));
    let root = own.path("lane");
    let recorded = |file: &str| {
        heard(|say| {
            recording::alone(&root, say, |_| {
                own.notes().is_ok_and(|notes| notes == 3)
                    && put(&root, "proof/ledger/core.txt", "recorded").is_ok()
                    && put(&root, file, "recorded").is_ok()
            })
        })
    };
    assert_eq!(recorded("proof/api/core.txt"), pass(&[]));
    assert_eq!(own.notes()?, 2);
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    assert_eq!(own.begun("a", "3"), Answer::Passed);
    let elsewhere = heard(|say| recording::alone(&root, say, |_| put(&root, "hooks/new", "recorded").is_ok()));
    assert_eq!(elsewhere, pass(&[]));
    assert_eq!(own.ended("b", "2"), changed(&own.place("lane/hooks/new")));
    Ok(())
}

#[test]
fn a_recording_that_cannot_be_noted_says_so_and_stands() -> Tested {
    let own = Repository::new()?;
    own.put(".git/sift-guard/calls", "no folder")?;
    let why = crate::failure(fs::read_dir(own.path(".git/sift-guard/calls")));
    let said = heard(|say| recording::alone(&own.path("one"), say, |_| true));
    assert_eq!(said, pass(&[format!("{UNCREDITED}: {why}").as_str()]));
    Ok(())
}

#[test]
fn the_record_of_the_reviewer_keeps_its_newest_files() -> Tested {
    let own = Repository::new()?;
    let old: Vec<String> = (0..MOST_REVIEWED).map(|number| format!("hash file-{number}\0")).collect();
    own.put(".git/sift-guard/reviewed", &old.concat())?;
    assert_eq!(own.reviewed("1", || own.put("one/AGENTS.md", "x"))?, Answer::Passed);
    let kept = fs::read_to_string(own.path(".git/sift-guard/reviewed"))?;
    let lines: Vec<&str> = kept.split_terminator('\0').collect();
    let last = format!("{} {}", xtask::seal::hashed(b"x"), own.place("one/AGENTS.md"));
    assert_eq!((lines.len(), lines.first(), lines.last()), (MOST_REVIEWED, Some(&"hash file-1"), Some(&last.as_str())));
    Ok(())
}

#[test]
fn records_that_another_call_holds_are_waited_for_and_not_for_ever() -> Tested {
    let own = Repository::new()?;
    let lock = own.path(".git/sift-guard/lock");
    let held = whole(&lock)?.ok_or("nobody else holds the lock")?;
    *own.clock.act.borrow_mut() = Some(Box::new(move || {
        drop(held);
        Ok(())
    }));
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/AGENTS.md", "changed")?;
    let _held = whole(&lock)?.ok_or("nobody else holds the lock")?;
    let refused = Answer::Refused(format!("{}: {BUSY}", xtask::events::UNLOOKED));
    assert_eq!(own.begun("a", "2"), refused);
    Ok(())
}

#[test]
fn a_bar_that_stamps_a_checkout_beside_a_call_blames_nobody_and_a_stamp_written_again_is_a_change() -> Tested {
    let own = tracked()?;
    for (tree, stamp) in [("one", ".git/sift-stamp"), ("lane", ".git/worktrees/lane/sift-stamp")] {
        let root = own.path(tree);
        assert_eq!(own.begun("a", tree), Answer::Passed);
        xtask::stamp::stamp(&root, &xtask::stamp::Sight::taken(&root, "a judge")?)?;
        assert!(own.path(stamp).is_file(), "{stamp}");
        assert_eq!(own.ended("a", tree), Answer::Passed, "{tree}");
        assert_eq!(own.begun(tree, tree), Answer::Passed);
        own.put(stamp, "forged")?;
        assert_eq!(own.ended(tree, tree), changed(&own.place(stamp)));
    }
    Ok(())
}

#[test]
fn a_stamp_that_goes_with_its_worktree_blames_nobody() -> Tested {
    let own = Repository::new()?;
    own.put(".git/worktrees/lane/sift-stamp", "passed")?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    fs::remove_dir_all(own.path("lane"))?;
    fs::remove_dir_all(own.path(".git/worktrees/lane"))?;
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    Ok(())
}

#[test]
fn a_guard_placed_beside_a_call_blames_nobody_and_what_else_changes_does() -> Tested {
    let own = tracked()?;
    let root = own.path("one");
    let program = format!(".git/sift-guard/{PROGRAM}");
    for text in ["a new guard", "a newer guard", "a newer guard"] {
        own.put("one/target/built", text)?;
        assert_eq!(own.begun("a", text), Answer::Passed);
        xtask::posted::place(&root, &own.path("one/target/built"))?;
        assert_eq!(fs::read_to_string(own.path(&program))?, text);
        assert_eq!(own.ended("a", text), Answer::Passed, "{text}");
    }
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/target/built", "the last guard")?;
    xtask::posted::place(&root, &own.path("one/target/built"))?;
    own.put("one/hooks/pre-commit", "changed")?;
    own.put(&program, "forged")?;
    let both = format!("{}, {}", own.place("one/hooks/pre-commit"), own.place(&program));
    assert_eq!(own.ended("a", "1"), changed(&both));
    Ok(())
}

#[cfg(windows)]
fn going(file: &Path) -> io::Result<Act> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    let held = fs::File::open(file)?;
    drop(fs::OpenOptions::new().access_mode(DELETE).custom_flags(DELETE_ON_CLOSE).open(file)?);
    Ok(Box::new(move || {
        drop(held);
        Ok(())
    }))
}

#[cfg(unix)]
fn going(file: &Path) -> io::Result<Act> {
    let (held, before) = (file.to_path_buf(), fs::metadata(file)?.permissions());
    crate::unreadable(file)?;
    Ok(Box::new(move || fs::set_permissions(held, before)))
}

#[test]
fn a_file_that_is_going_is_looked_at_again_and_one_that_never_goes_is_told() -> Tested {
    let own = Repository::new()?;
    for (id, name, goes) in [("1", "one/xtask/src/a.rs", true), ("2", "one/hooks/pre-commit", false)] {
        own.put(name, "a longer text than the one before, so that it is read again")?;
        let file = own.path("one").join(name.trim_start_matches("one/"));
        let end = going(&file)?;
        let denied = fs::read(&file);
        assert_eq!(denied.as_ref().err().map(io::Error::kind), Some(io::ErrorKind::PermissionDenied));
        let told = Answer::Refused(format!("{UNLOOKED}: {}: {}", file.display(), crate::failure(denied)));
        let since = own.clock.now();
        let kept = if goes { own.clock.act.replace(Some(end)) } else { Some(end) };
        assert_eq!(own.begun("a", id), if goes { Answer::Passed } else { told });
        assert_eq!(own.clock.now().saturating_sub(since), if goes { MOMENT } else { REVIEWERS_TIME });
        drop(kept);
    }
    Ok(())
}
