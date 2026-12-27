use std::fs;
use std::io;
use std::rc::Rc;

use serde_json::{Value, json};
use xtask::guard::Answer;
use xtask::holds::whole;
use xtask::recording;
use xtask::states::parsed;
use xtask::turns::Clock;

use crate::guard_after::{Called, Repository, changed, joined, stood};
use crate::{Tested, heard, pass, put};

const AGENTS: &str = "one/.claude/worktrees/agent";
const AGENTS_STAMP: &str = ".git/worktrees/agent/sift-stamp";
const HASHES: &str = ".git/sift-guard/hashes";

fn lent() -> io::Result<Repository> {
    let own = Repository::new()?;
    joined(&own, "agent", AGENTS)?;
    own.put(AGENTS_STAMP, "passed")?;
    Ok(own)
}

fn shell() -> Value {
    json!({"tool_name": "Bash", "tool_input": {"command": "sh docs/run.sh"}})
}

fn standing(own: &Repository, stand: &str, event: &str) -> Answer {
    stood(own, stand, &Called { agent: Some("a"), id: "1", event }, &shell())
}

fn reviewing(own: &Repository, stand: &str, event: &str, asked: &Value) -> Answer {
    stood(own, stand, &Called { agent: None, id: "2", event }, asked)
}

fn reviewer(own: &Repository, event: &str, asked: &Value) -> Answer {
    reviewing(own, "one", event, asked)
}

fn emptied(own: &Repository, tree: &str) -> io::Result<()> {
    for entry in fs::read_dir(own.path(tree))? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else if entry.file_name() != ".git" {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[test]
fn a_worktree_of_an_agent_that_goes_with_its_pointer_last_blames_no_call_that_stands_elsewhere() -> Tested {
    for stand in ["one", "lane", "one/.claude/worktrees/agent-2"] {
        let own = lent()?;
        assert_eq!(standing(&own, stand, "PreToolUse"), Answer::Passed);
        emptied(&own, AGENTS)?;
        fs::remove_file(own.path(AGENTS_STAMP))?;
        assert!(own.path(AGENTS).join(".git").is_file());
        assert_eq!(standing(&own, stand, "PostToolUse"), Answer::Passed, "{stand}");
    }
    Ok(())
}

#[test]
fn a_call_that_removes_a_gate_file_of_the_worktree_it_stands_in_is_told() -> Tested {
    for stand in [AGENTS.to_owned(), format!("{AGENTS}/xtask/src")] {
        let own = lent()?;
        assert_eq!(standing(&own, &stand, "PreToolUse"), Answer::Passed);
        fs::remove_file(own.path(AGENTS).join("AGENTS.md"))?;
        fs::remove_file(own.path(AGENTS_STAMP))?;
        let both = format!("{}, {}", own.place(&format!("{AGENTS}/AGENTS.md")), own.place(AGENTS_STAMP));
        assert_eq!(standing(&own, &stand, "PostToolUse"), changed(&both), "{stand}");
    }
    Ok(())
}

#[test]
fn a_file_changed_in_the_worktree_of_another_agent_is_a_change_wherever_the_call_stands() -> Tested {
    let own = lent()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put(&format!("{AGENTS}/AGENTS.md"), "changed")?;
    assert_eq!(own.ended("a", "1"), changed(&own.place(&format!("{AGENTS}/AGENTS.md"))));
    Ok(())
}

#[test]
fn a_worktree_without_its_pointer_loses_files_for_as_long_as_it_takes_and_blames_nobody() -> Tested {
    let own = Repository::new()?;
    assert_eq!((own.begun("a", "1"), own.begun("b", "2")), (Answer::Passed, Answer::Passed));
    fs::remove_file(own.path("lane/.git"))?;
    fs::remove_file(own.path("lane/AGENTS.md"))?;
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    fs::remove_dir_all(own.path("lane/proof"))?;
    assert_eq!(own.ended("b", "2"), Answer::Passed);
    assert!(own.path(".git/worktrees/lane/gitdir").is_file());
    Ok(())
}

#[test]
fn a_file_changed_in_a_worktree_that_goes_is_told_unless_the_worktree_is_gone_in_time() -> Tested {
    for goes in [true, false] {
        let own = Repository::new()?;
        assert_eq!(own.begun("a", "1"), Answer::Passed);
        own.put("lane/AGENTS.md", "changed")?;
        fs::remove_file(own.path("lane/.git"))?;
        let registered = own.path(".git/worktrees/lane");
        let act = move || if goes { fs::remove_dir_all(registered) } else { Ok(()) };
        *own.clock.act.borrow_mut() = Some(Box::new(act));
        let told = if goes { Answer::Passed } else { changed(&own.place("lane/AGENTS.md")) };
        assert_eq!(own.ended("a", "1"), told, "{goes}");
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Beside<'a> {
    agent: &'a str,
    reviewer: &'a str,
    asked: &'a Value,
    files: &'a [&'a str],
    agent_waits: bool,
}

fn overlapped(own: &Rc<Repository>, beside: &Beside<'_>) -> io::Result<Answer> {
    assert_eq!(standing(own, beside.agent, "PreToolUse"), Answer::Passed);
    assert_eq!(reviewing(own, beside.reviewer, "PreToolUse", beside.asked), Answer::Passed);
    for file in beside.files {
        own.put(file, "changed meanwhile")?;
    }
    if beside.agent_waits {
        let (within, stand, asked) = (Rc::clone(own), beside.reviewer.to_owned(), beside.asked.clone());
        *own.clock.act.borrow_mut() = Some(Box::new(move || {
            assert_eq!(reviewing(&within, &stand, "PostToolUse", &asked), Answer::Passed);
            Ok(())
        }));
    } else {
        assert_eq!(reviewing(own, beside.reviewer, "PostToolUse", beside.asked), Answer::Passed);
    }
    let answer = standing(own, beside.agent, "PostToolUse");
    assert!(own.clock.act.borrow().is_none(), "the call of the reviewer ended");
    Ok(answer)
}

fn assert_credited_with_its_file_alone(tool: &str, key: &str) -> Tested {
    let theirs = format!("{AGENTS}/AGENTS.md");
    for agent_waits in [true, false] {
        let own = Rc::new(lent()?);
        for (named, file) in [
            (json!("AGENTS.md"), "one/AGENTS.md"),
            (json!(own.path("lane/proof/seal")), "lane/proof/seal"),
            (json!(own.path(&theirs)), theirs.as_str()),
        ] {
            let asked = json!({"tool_name": tool, "tool_input": {key: named}});
            own.put(file, "as it was before")?;
            own.put("one/hooks/pre-commit", "as it was before")?;
            let alone = Beside { agent: "one", reviewer: "one", asked: &asked, files: &[file], agent_waits };
            assert_eq!(overlapped(&own, &alone)?, Answer::Passed, "{tool} {file}");
            own.put(file, "as it was before")?;
            let more = Beside { files: &[file, "one/hooks/pre-commit"], ..alone };
            assert_eq!(overlapped(&own, &more)?, changed(&own.place("one/hooks/pre-commit")), "{tool} {file}");
            fs::remove_dir_all(own.path(".git/sift-guard/held"))?;
            fs::remove_file(own.path(".git/sift-guard/faults"))?;
        }
    }
    Ok(())
}

#[test]
fn a_write_of_the_reviewer_is_credited_with_the_file_it_names_alone() -> Tested {
    assert_credited_with_its_file_alone("Write", "file_path")
}

#[test]
fn an_edit_of_the_reviewer_is_credited_with_the_file_it_names_alone() -> Tested {
    assert_credited_with_its_file_alone("Edit", "file_path")
}

#[test]
fn an_edit_of_several_places_of_the_reviewer_is_credited_with_the_file_it_names_alone() -> Tested {
    assert_credited_with_its_file_alone("MultiEdit", "file_path")
}

#[test]
fn an_edit_of_a_notebook_of_the_reviewer_is_credited_with_the_file_it_names_alone() -> Tested {
    assert_credited_with_its_file_alone("NotebookEdit", "notebook_path")
}

fn assert_blames_only_who_stands_there(first: usize) -> Tested {
    let within = format!("{AGENTS}/xtask/src");
    let (changes, adds, comes) =
        (format!("{AGENTS}/AGENTS.md"), format!("{AGENTS}/proof/new"), format!("{AGENTS}/hooks/new"));
    let elsewhere = ["one/AGENTS.md", "one/hooks/new", "lane/AGENTS.md", ".git/config"];
    let kept = [changes.as_str(), adds.as_str(), AGENTS_STAMP];
    let all = [&elsewhere[..], &kept].concat();
    let cases = [
        ("one", "one", &all[..], &[][..]),
        ("lane", "one", &all, &[]),
        ("one/.claude/worktrees/agent-2", "one", &all, &[]),
        ("one", AGENTS, &all, &[]),
        ("lane", AGENTS, &all, &[]),
        (AGENTS, AGENTS, &all, &[]),
        (AGENTS, within.as_str(), &all, &[]),
        (AGENTS, "one", &elsewhere, &[]),
        (AGENTS, "one", &all, &kept),
        (AGENTS, "lane", &all, &kept),
        (AGENTS, "one/.claude/worktrees/agent-2", &all, &kept),
        (within.as_str(), "one", &[comes.as_str()], &[comes.as_str()]),
    ];
    for agent_waits in [true, false] {
        for (agent, reviewer, files, told) in cases.into_iter().skip(first).step_by(2) {
            let own = Rc::new(lent()?);
            let answer = overlapped(&own, &Beside { agent, reviewer, asked: &shell(), files, agent_waits })?;
            let places: Vec<String> = told.iter().map(|file| own.place(file)).collect();
            let expected = if places.is_empty() { Answer::Passed } else { changed(&places.join(", ")) };
            assert_eq!(answer, expected, "{agent} beside {reviewer}: {files:?}");
        }
    }
    Ok(())
}

#[test]
fn a_change_a_shell_call_of_the_reviewer_spans_in_the_worktree_of_an_agent_blames_only_who_stands_there() -> Tested {
    assert_blames_only_who_stands_there(0)
}

#[test]
fn a_change_a_shell_call_of_the_reviewer_spans_blames_only_who_stands_there_in_every_second_case() -> Tested {
    assert_blames_only_who_stands_there(1)
}

#[test]
fn a_worktree_that_a_shell_call_of_the_reviewer_brings_up_to_date_holds_no_call_that_stands_elsewhere() -> Tested {
    for stand in ["one", "lane"] {
        let own = lent()?;
        let brought = || {
            for file in ["AGENTS.md", "proof/ledger/core.txt"] {
                fs::copy(own.path("one").join(file), own.path(AGENTS).join(file))?;
            }
            own.put(&format!("{AGENTS}/proof/expectations/core.txt"), "signed")
        };
        assert_eq!(standing(&own, stand, "PreToolUse"), Answer::Passed);
        assert_eq!(own.reviewed("2", brought)?, Answer::Passed);
        assert_eq!(standing(&own, stand, "PostToolUse"), Answer::Passed, "{stand}");
    }
    Ok(())
}

#[test]
fn a_file_the_reviewer_named_stays_its_own_when_a_shell_call_of_the_reviewer_spans_it() -> Tested {
    let file = format!("{AGENTS}/AGENTS.md");
    for shell_ends_last in [true, false] {
        let own = lent()?;
        let edit = json!({"tool_name": "Edit", "tool_input": {"file_path": own.path(&file)}});
        let named = |event: &str| stood(&own, "one", &Called { agent: None, id: "3", event }, &edit);
        assert_eq!(standing(&own, AGENTS, "PreToolUse"), Answer::Passed);
        assert_eq!((reviewer(&own, "PreToolUse", &shell()), named("PreToolUse")), (Answer::Passed, Answer::Passed));
        own.put(&file, "by the reviewer")?;
        let ended = || reviewer(&own, "PostToolUse", &shell());
        let ends = if shell_ends_last { [named("PostToolUse"), ended()] } else { [ended(), named("PostToolUse")] };
        assert_eq!(ends, [Answer::Passed, Answer::Passed]);
        assert_eq!(standing(&own, AGENTS, "PostToolUse"), Answer::Passed, "{shell_ends_last}");
    }
    Ok(())
}

#[test]
fn a_file_the_reviewer_named_before_is_told_when_the_agent_that_stands_there_changes_it_again() -> Tested {
    let file = format!("{AGENTS}/AGENTS.md");
    let own = lent()?;
    let edit = json!({"tool_name": "Edit", "tool_input": {"file_path": own.path(&file)}});
    assert_eq!(reviewer(&own, "PreToolUse", &edit), Answer::Passed);
    own.put(&file, "by the reviewer")?;
    assert_eq!(reviewer(&own, "PostToolUse", &edit), Answer::Passed);
    assert_eq!(standing(&own, AGENTS, "PreToolUse"), Answer::Passed);
    assert_eq!(own.reviewed("3", || own.put(&file, "by the agent"))?, Answer::Passed);
    assert_eq!(standing(&own, AGENTS, "PostToolUse"), changed(&own.place(&file)));
    Ok(())
}

#[test]
fn a_credit_without_a_mark_as_an_older_guard_wrote_it_excuses_the_agent_that_stands_in_the_worktree_too() -> Tested {
    let own = lent()?;
    let file = format!("{AGENTS}/AGENTS.md");
    let (hash, place) = (xtask::seal::hashed(b"by the reviewer"), xtask::states::place_of(&own.path(&file)));
    own.put(".git/sift-guard/reviewed", &format!("{hash} {place}\0"))?;
    assert_eq!(standing(&own, AGENTS, "PreToolUse"), Answer::Passed);
    own.put(&file, "by the reviewer")?;
    assert_eq!(standing(&own, AGENTS, "PostToolUse"), Answer::Passed);
    Ok(())
}

#[test]
fn a_worktree_that_a_shell_call_of_the_reviewer_empties_blames_not_the_agent_that_stands_in_it() -> Tested {
    let own = lent()?;
    assert_eq!(standing(&own, AGENTS, "PreToolUse"), Answer::Passed);
    assert_eq!(own.reviewed("2", || emptied(&own, AGENTS))?, Answer::Passed);
    assert_eq!(standing(&own, AGENTS, "PostToolUse"), Answer::Passed);
    Ok(())
}

#[test]
fn a_file_that_is_being_written_is_no_file_of_the_gate() -> Tested {
    let own = Repository::new()?;
    own.put("one/proof/seal.writing", "half")?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    fs::remove_file(own.path("one/proof/seal.writing"))?;
    own.put("one/proof/ledger/core.txt.writing", "half")?;
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    own.put("one/proof/seal.writings", "whole")?;
    assert_eq!(own.begun("b", "2"), Answer::Passed);
    fs::remove_file(own.path("one/proof/seal.writings"))?;
    assert_eq!(own.ended("b", "2"), changed(&own.place("one/proof/seal.writings")));
    Ok(())
}

#[test]
fn a_part_of_a_proof_run_that_records_between_the_look_and_the_verdict_blames_nobody() -> Tested {
    let own = Repository::new()?;
    let root = own.path("lane");
    let recorded = |text: &'static str| {
        let root = root.clone();
        move || heard(|say| recording::alone(&root, say, |_| put(&root, "proof/ledger/core.txt", text).is_ok()))
    };
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    assert_eq!(recorded("part one")(), pass(&[]));
    let held = whole(&own.path(".git/sift-guard/lock"))?.ok_or("nobody else holds the lock")?;
    let next = recorded("part two");
    *own.clock.act.borrow_mut() = Some(Box::new(move || {
        drop(held);
        assert_eq!(next(), pass(&[]));
        Ok(())
    }));
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    assert_eq!(fs::read_to_string(root.join("proof/ledger/core.txt"))?, "part two");
    Ok(())
}

#[test]
fn a_call_of_the_reviewer_that_begins_during_the_look_is_waited_for() -> Tested {
    let own = Rc::new(Repository::new()?);
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/AGENTS.md", "by the reviewer")?;
    let held = whole(&own.path(".git/sift-guard/lock"))?.ok_or("nobody else holds the lock")?;
    let within = Rc::clone(&own);
    *own.clock.act.borrow_mut() = Some(Box::new(move || {
        drop(held);
        assert_eq!(reviewer(&within, "PreToolUse", &shell()), Answer::Passed);
        let last = Rc::clone(&within);
        *within.clock.act.borrow_mut() = Some(Box::new(move || {
            let file = last.path("one/AGENTS.md");
            xtask::credits::credit_file(&last.path("one"), &file, b"by the reviewer")?;
            assert_eq!(reviewer(&last, "PostToolUse", &shell()), Answer::Passed);
            Ok(())
        }));
        Ok(())
    }));
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    Ok(())
}

#[test]
fn a_change_is_told_at_once_where_the_reviewer_rests_whatever_was_credited_before() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.reviewed("1", || own.put("one/proof/seal", "by the reviewer"))?, Answer::Passed);
    assert_eq!(own.begun("a", "2"), Answer::Passed);
    own.put("one/AGENTS.md", "changed")?;
    let since = own.clock.now();
    assert_eq!(own.ended("a", "2"), changed(&own.place("one/AGENTS.md")));
    assert_eq!(own.clock.now(), since);
    Ok(())
}

#[test]
fn hashes_that_are_no_text_are_made_anew() -> Tested {
    let own = Repository::new()?;
    own.put(HASHES, "")?;
    fs::write(own.path(HASHES), [0xff, 0xfe, 0x00])?;
    assert_eq!((own.begun("a", "1"), own.ended("a", "1")), (Answer::Passed, Answer::Passed));
    let look = parsed(&fs::read_to_string(own.path(HASHES))?).ok_or("the hashes are read again")?;
    assert!(look.values().any(|states| states.contains_key("AGENTS.md")));
    Ok(())
}
