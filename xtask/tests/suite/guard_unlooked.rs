use std::fs;
use std::io;

use serde_json::json;
use xtask::blames::LEFT_UNKNOWN;
use xtask::events::{NEWS, UNLOOKED, UNLOOKED_AFTER, UNNOTED, UNTOLD_REVIEWER};
use xtask::guard::Answer;
use xtask::guard_folder::{BUSY, MOMENT, UNUSABLE};
use xtask::holds::whole;
use xtask::notes::UNREADABLE_NOTE;

use crate::Tested;
use crate::guard_after::{Called, Repository, changed, silence, told};

const NO_TEXT: [u8; 4] = [0xff, 0xfe, b'\n', 0];

fn read(own: &Repository) -> Answer {
    own.asked(&Called { agent: None, id: "", event: "PostToolUse" }, "Read", &json!({}))
}

fn unseen(agent: &str, why: &str) -> String {
    format!("{agent} {LEFT_UNKNOWN}: {why}")
}

fn news(faults: &[String]) -> Answer {
    told("PostToolUse", &format!("{NEWS}: {}", faults.join("; ")))
}

fn assert_told_once(own: &Repository, why: &str) {
    assert_eq!(own.begun("a", "after"), Answer::Passed, "the agent is not held");
    assert_eq!(read(own), news(&[unseen("a", why)]));
    assert_eq!(read(own), Answer::Passed);
    assert_eq!(own.ended("a", "after"), Answer::Passed, "what the guard writes blames nobody");
}

#[test]
fn a_look_that_the_lock_of_the_records_prevents_is_told_to_the_reviewer() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/AGENTS.md", "changed")?;
    let held = whole(&own.path(".git/sift-guard/lock"))?.ok_or("nobody else holds the lock")?;
    assert_eq!(own.ended("a", "1"), Answer::Refused(format!("{UNLOOKED_AFTER}: {BUSY}")));
    assert_eq!(read(&own), told("PostToolUse", &format!("{UNNOTED}: {BUSY}")));
    drop(held);
    assert_told_once(&own, BUSY);
    Ok(())
}

#[test]
fn a_look_that_a_file_open_without_sharing_prevents_is_told_to_the_reviewer() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a\n", "1"), Answer::Passed);
    own.put("one/xtask/src/a.rs", "a longer text than the one before, so that it is read again")?;
    let file = own.path("one").join("xtask/src/a.rs");
    let before = fs::metadata(&file)?.permissions();
    let shut = crate::unreadable(&file)?;
    let why = format!("{}: {}", file.display(), crate::failure(fs::read(&file)));
    assert_eq!(own.ended("a\n", "1"), Answer::Refused(format!("{UNLOOKED_AFTER}: {why}")));
    drop(shut);
    fs::set_permissions(&file, before)?;
    assert_told_once(&own, &why);
    Ok(())
}

#[test]
fn a_look_whose_note_cannot_be_read_is_told_to_the_reviewer_for_each_call() -> Tested {
    let own = Repository::new()?;
    assert_eq!((own.begun("a", "1"), own.begun("b", "2")), (Answer::Passed, Answer::Passed));
    for note in fs::read_dir(own.path(".git/sift-guard/calls"))? {
        fs::write(note?.path(), "cut short")?;
    }
    let refused = || Answer::Refused(format!("{UNLOOKED_AFTER}: {UNREADABLE_NOTE}"));
    assert_eq!((own.ended("a", "1"), own.ended("b", "2")), (refused(), refused()));
    let Answer::Told(heard) = read(&own) else { return Err("the reviewer is told nothing".into()) };
    for agent in ["a", "b"] {
        assert_eq!(heard.matches(&unseen(agent, UNREADABLE_NOTE)).count(), 1, "{agent}");
    }
    assert_eq!(read(&own), Answer::Passed);
    Ok(())
}

#[test]
fn a_file_that_is_shared_again_in_time_is_looked_at_and_its_change_told() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/xtask/src/a.rs", "a longer text than the one before, so that it is read again")?;
    let file = own.path("one").join("xtask/src/a.rs");
    let before = fs::metadata(&file)?.permissions();
    let shut = crate::unreadable(&file)?;
    *own.clock.act.borrow_mut() = Some(Box::new(move || {
        drop(shut);
        fs::set_permissions(file, before)
    }));
    let since = xtask::turns::Clock::now(&own.clock);
    assert_eq!(own.ended("a", "1"), changed(&own.place("one/xtask/src/a.rs")));
    assert_eq!(xtask::turns::Clock::now(&own.clock).saturating_sub(since), MOMENT);
    Ok(())
}

#[test]
fn records_that_hold_no_text_are_read_as_far_as_they_do() -> Tested {
    let own = Repository::new()?;
    let place = own.place("one/AGENTS.md");
    let written = |name: &str, rest: &str| -> io::Result<()> {
        fs::write(own.path(&format!(".git/sift-guard/{name}")), [&NO_TEXT[..], rest.as_bytes()].concat())
    };
    written("reviewed", &format!("{} {place}\0", xtask::seal::hashed(b"by the reviewer")))?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/AGENTS.md", "by the reviewer")?;
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    written("faults", "\nnew a made-up fault\n")?;
    assert_eq!(own.begun("a", "2"), Answer::Passed);
    own.put("one/proof/seal", "changed")?;
    assert_eq!(own.ended("a", "2"), changed(&own.place("one/proof/seal")));
    let Answer::Told(heard) = read(&own) else { return Err("the reviewer is told nothing".into()) };
    let blamed = format!("a changed {}", own.place("one/proof/seal"));
    assert_eq!(["a made-up fault; ", &blamed].map(|fault| heard.matches(fault).count()), [1, 1]);
    assert_eq!(read(&own), Answer::Passed);
    written(&format!("held/{}", xtask::seal::hashed_whole(b"a")), &format!("\n{place}\n"))?;
    let Answer::Refused(holding) = own.begun("a", "3") else { return Err("the agent is not held".into()) };
    assert_eq!(holding.matches(&format!("{place} {}", xtask::events::HOLDING)).count(), 1);
    Ok(())
}

#[test]
fn a_record_that_cannot_be_used_is_named_with_what_to_do() -> Tested {
    let own = Repository::new()?;
    let hold = format!("held/{}", xtask::seal::hashed_whole(b"a"));
    for name in ["reviewed", "faults", "hashes", hold.as_str()] {
        fs::create_dir_all(own.path(&format!(".git/sift-guard/{name}")))?;
    }
    let why = |name: &str| {
        let file = own.path(&format!(".git/sift-guard/{name}"));
        format!("{}: {UNUSABLE}: {}", own.place(&format!(".git/sift-guard/{name}")), crate::failure(fs::read(file)))
    };
    assert_eq!(own.begun("a", "1"), Answer::Refused(format!("{UNLOOKED}: {}", why(&hold))));
    assert_eq!(own.begun("b", "2"), Answer::Refused(format!("{UNLOOKED}: {}", why("hashes"))));
    assert_eq!(read(&own), told("PostToolUse", &format!("{UNNOTED}: {}", why("faults"))));
    fs::remove_dir(own.path(".git/sift-guard/hashes"))?;
    fs::remove_dir(own.path(".git/sift-guard/faults"))?;
    fs::create_dir_all(own.path(".git/sift-guard/unlooked/odd"))?;
    assert_eq!(read(&own), told("PostToolUse", &format!("{UNNOTED}: {}", why("unlooked/odd"))));
    assert_eq!(own.begun("b", "3"), Answer::Passed);
    assert_eq!(own.ended("b", "3"), Answer::Refused(format!("{UNLOOKED_AFTER}: {}", why("reviewed"))));
    Ok(())
}

#[test]
fn a_judgement_that_took_too_long_after_a_call_that_may_write_is_told_to_the_reviewer() -> Tested {
    let own = Repository::new()?;
    let slow = "it took too long";
    let late = |agent: Option<&str>, event: &str, tool: &str| {
        let call = json!({"agent_id": agent, "tool_name": tool, "hook_event_name": event, "tool_use_id": "1"});
        silence(&own, &call.to_string())
    };
    let after = || Answer::Refused(format!("{UNLOOKED_AFTER}: {slow}"));
    assert_eq!(late(Some("a"), "PreToolUse", "Bash"), Answer::Refused(format!("{UNLOOKED}: {slow}")));
    assert_eq!(late(Some("a"), "PostToolUse", "Read"), after());
    assert_eq!(late(None, "PostToolUse", "Bash"), told("PostToolUse", &format!("{UNNOTED}: {slow}")));
    assert_eq!(read(&own), Answer::Passed);
    own.put(".git/sift-guard/unlooked/cut.writing", "new cut sh")?;
    assert_eq!((late(Some("a"), "PostToolUse", "Bash"), late(Some("b"), "PostToolUse", "Bash")), (after(), after()));
    let Answer::Told(heard) = read(&own) else { return Err("the reviewer is told nothing".into()) };
    assert_eq!([unseen("a", slow), unseen("b", slow)].map(|fault| heard.matches(&fault).count()), [1, 1]);
    assert_eq!(heard.matches("cut sh").count(), 0);
    assert_eq!(read(&own), Answer::Passed);
    fs::remove_dir_all(own.path(".git"))?;
    let why = crate::failure(fs::read(own.path(".git")));
    let neither = Answer::Refused(format!("{UNLOOKED_AFTER}: {slow}, {UNTOLD_REVIEWER}: {why}"));
    assert_eq!(late(Some("a"), "PostToolUse", "Bash"), neither);
    Ok(())
}
