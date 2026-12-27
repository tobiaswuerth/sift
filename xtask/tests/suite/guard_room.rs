use std::fs;

use serde_json::json;
use xtask::blames::{LEFT_UNKNOWN, MOST_FAULTS};
use xtask::events::{NEWS, UNLOOKED_AFTER};
use xtask::guard::Answer;
use xtask::notes::NOTE_GONE;

use crate::Tested;
use crate::guard_after::{Called, Repository, changed, told};

#[test]
fn as_many_new_faults_as_the_record_holds_are_all_kept_and_none_is_only_counted() -> Tested {
    let own = Repository::new()?;
    let faults = |lead: &str, numbers: std::ops::Range<usize>| {
        numbers.map(|number| format!("{lead} fault {number}\n")).collect::<Vec<_>>().concat()
    };
    let record = format!("told an old fault\n{}", faults("new", 0..MOST_FAULTS));
    own.put(".git/sift-guard/faults", &record)?;
    own.asked(&Called { agent: None, id: "", event: "PostToolUse" }, "Read", &json!({}));
    let kept = fs::read_to_string(own.path(".git/sift-guard/faults"))?;
    assert_eq!(kept, format!("{}{}", faults("told", 0..8), faults("new", 8..MOST_FAULTS)));
    Ok(())
}

#[test]
fn a_call_whose_note_is_gone_when_it_ends_is_a_look_that_failed_and_is_told() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/AGENTS.md", "changed")?;
    fs::remove_dir_all(own.path(".git/sift-guard/calls"))?;
    assert_eq!(own.ended("a", "1"), Answer::Refused(format!("{UNLOOKED_AFTER}: {NOTE_GONE}")));
    let read = own.asked(&Called { agent: None, id: "", event: "PostToolUse" }, "Read", &json!({}));
    assert_eq!(read, told("PostToolUse", &format!("{NEWS}: a {LEFT_UNKNOWN}: {NOTE_GONE}")));
    Ok(())
}

#[test]
fn the_files_by_which_git_knows_where_a_checkout_stands_are_files_of_the_gate() -> Tested {
    for file in [".git/HEAD", ".git/config.worktree", ".git/info/grafts", ".git/shallow"] {
        let own = Repository::new()?;
        assert_eq!(own.begun("a", "1"), Answer::Passed);
        own.put(file, "ref: refs/heads/another\n")?;
        assert_eq!(own.ended("a", "1"), changed(&own.place(file)), "{file}");
    }
    Ok(())
}

#[test]
fn the_end_of_a_call_that_the_guard_never_saw_begin_is_a_look_that_failed_too() -> Tested {
    let own = Repository::new()?;
    let gone = Answer::Refused(format!("{UNLOOKED_AFTER}: {NOTE_GONE}"));
    assert_eq!(own.ran(Some("a"), "2", "PostToolUseFailure", "false"), gone);
    assert_eq!(own.ran(Some("a"), "", "PostToolUse", "ls"), Answer::Passed, "an event that names no call");
    Ok(())
}
