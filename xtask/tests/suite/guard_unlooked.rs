use std::fs;
use std::io;
use std::path::Path;

use serde_json::json;
use xtask::blames::{self, JOINED, LEFT_UNKNOWN, MOST_FAULTS, MOST_TAKEN, STUCK, UNWRITABLE, Unseen};
use xtask::events::{NEWS, UNLOOKED, UNLOOKED_AFTER, UNNOTED, UNTOLD_REVIEWER};
use xtask::guard::Answer;
use xtask::guard_folder::{BUSY, GuardFolder, MOMENT, UNUSABLE};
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
    assert_eq!(read(&own), news(&[why("faults")]));
    fs::remove_dir(own.path(".git/sift-guard/hashes"))?;
    fs::remove_dir(own.path(".git/sift-guard/faults"))?;
    fs::create_dir_all(own.path(".git/sift-guard/unlooked/odd"))?;
    assert_eq!(read(&own), news(&[why("unlooked/odd")]));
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

const FAULTS: &str = ".git/sift-guard/faults";

fn missed(own: &Repository, numbers: std::ops::Range<usize>) -> io::Result<()> {
    let folder = GuardFolder { git: own.path("one/.git") };
    numbers.map(|number| format!("{number:03}")).try_for_each(|id| {
        blames::unseen(&folder, &Unseen { agent: &format!("b{id}"), id: &id, why: "a made-up reason" })
    })
}

fn blamed(own: &Repository, agent: &str) -> Result<String, Box<dyn std::error::Error>> {
    assert_eq!(own.begun(agent, "blamed"), Answer::Passed);
    own.put("one/AGENTS.md", &format!("changed by {agent}"))?;
    let place = own.place("one/AGENTS.md");
    assert_eq!(own.ended(agent, "blamed"), changed(&place));
    let hold = own.place(&format!(".git/sift-guard/held/{}", xtask::seal::hashed_whole(agent.as_bytes())));
    Ok(format!("{agent} changed {place}; to let it go on, delete \"{hold}\""))
}

fn heard(own: &Repository) -> Vec<String> {
    let mut found = Vec::new();
    while let Answer::Told(answer) = read(own) {
        found.push(answer);
    }
    found
}

fn waiting(own: &Repository) -> io::Result<usize> {
    Ok(fs::read_dir(own.path(".git/sift-guard/unlooked"))?.count())
}

#[test]
fn a_change_is_told_first_however_many_looks_failed_after_it_and_those_left_out_are_counted() -> Tested {
    let own = Repository::new()?;
    let change = "a changed one file";
    let looks = (0..MOST_FAULTS - 6).map(|id| format!("new {}\n", unseen(&format!("c{id}"), "a made-up reason")));
    own.put(FAULTS, &format!("{}new {change}\n", looks.collect::<Vec<_>>().concat()))?;
    missed(&own, 0..10)?;
    let Answer::Told(first) = read(&own) else { return Err("the reviewer is told nothing".into()) };
    assert!(first.contains(&format!("{NEWS}: {change}; ")), "{first}");
    let kept = fs::read_to_string(own.path(FAULTS))?;
    assert_eq!((kept.lines().count(), kept.lines().last()), (MOST_FAULTS, Some(format!("new 6 {JOINED}").as_str())));
    let rest = heard(&own).concat();
    let named = |answers: &str| answers.matches(LEFT_UNKNOWN).count();
    assert_eq!((named(&first), named(&rest), rest.matches(JOINED).count()), (7, MOST_FAULTS - 9, 1));
    Ok(())
}

#[test]
fn of_many_records_a_call_takes_a_part_behind_what_the_faults_hold_and_each_is_told_once() -> Tested {
    let own = Repository::new()?;
    own.put(FAULTS, "new a changed one file\n")?;
    let all = MOST_TAKEN + 20;
    missed(&own, 0..all)?;
    let Answer::Told(first) = read(&own) else { return Err("the reviewer is told nothing".into()) };
    assert!(first.contains(&format!("{NEWS}: a changed one file; ")), "{first}");
    assert_eq!(waiting(&own)?, 20);
    let told = first + &heard(&own).concat();
    let once = (0..all).filter(|id| told.matches(&format!("b{id:03} {LEFT_UNKNOWN}")).count() == 1).count();
    assert_eq!((once, told.matches(JOINED).count(), waiting(&own)?), (all, 0, 0));
    Ok(())
}

#[test]
fn a_record_that_a_call_noted_and_was_cut_off_before_it_removed_is_not_counted_again() -> Tested {
    let own = Repository::new()?;
    missed(&own, 1..2)?;
    let file = fs::read_dir(own.path(".git/sift-guard/unlooked"))?.next().ok_or("a record is there")??;
    let name = file.file_name().to_string_lossy().into_owned();
    let fault = unseen("b001", "a made-up reason");
    own.put(FAULTS, &format!("new {fault}\ntaken unlooked/{name}\n"))?;
    let change = blamed(&own, "a")?;
    assert_eq!(read(&own), news(&[fault.clone(), change.clone()]));
    assert_eq!(waiting(&own)?, 0);
    assert_eq!(fs::read_to_string(own.path(FAULTS))?, format!("told {fault}\ntold {change}\n"));
    assert_eq!(read(&own), Answer::Passed);
    Ok(())
}

#[test]
fn faults_that_cannot_be_written_are_named_and_what_happens_meanwhile_is_told_with_its_file() -> Tested {
    let own = Repository::new()?;
    own.put(FAULTS, "new an older fault\n")?;
    let blocked = own.path(&format!("{FAULTS}.writing"));
    fs::create_dir(&blocked)?;
    let unwritten = format!("{}: {UNWRITABLE}: {}", own.place(FAULTS), crate::failure(fs::File::create(&blocked)));
    let change = blamed(&own, "a")?;
    let refused = own.begun("a", "2");
    assert_eq!(refused, Answer::Refused(format!("{} {}", own.place("one/AGENTS.md"), xtask::events::HOLDING)));
    missed(&own, 1..2)?;
    let Answer::Told(first) = read(&own) else { return Err("the reviewer is told nothing".into()) };
    let within = |text: &str| first.matches(json!(text).to_string().trim_matches('"')).count();
    let said = [change.as_str(), &unseen("b001", "a made-up reason"), "an older fault", &unwritten].map(within);
    assert_eq!(said, [1, 1, 1, 1], "{first}");
    assert_eq!(read(&own), news(&["an older fault".to_owned(), unwritten]));
    let later = blamed(&own, "c")?;
    fs::remove_dir(&blocked)?;
    assert_eq!(read(&own), news(&["an older fault".to_owned(), later]));
    assert_eq!(read(&own), Answer::Passed);
    Ok(())
}

#[test]
fn told_faults_go_first_and_a_count_grows_by_the_oldest_that_join_it() -> Tested {
    let own = Repository::new()?;
    let lines = |lead: &str, many: usize| {
        (0..many).map(|number| format!("{lead} fault {number}\n")).collect::<Vec<_>>().concat()
    };
    own.put(FAULTS, &format!("{}{}", lines("told", 3), lines("new", MOST_FAULTS - 2)))?;
    let change = blamed(&own, "a")?;
    let kept = fs::read_to_string(own.path(FAULTS))?;
    assert_eq!(kept, format!("told fault 2\n{}new {change}\n", lines("new", MOST_FAULTS - 2)));
    own.put(FAULTS, &format!("{}new 5 {JOINED}\ntold fault\n", lines("new", MOST_FAULTS - 1)))?;
    let second = blamed(&own, "c")?;
    let later = fs::read_to_string(own.path(FAULTS))?;
    let newer = lines("new", MOST_FAULTS - 1).split_once('\n').map_or_default(|(_, rest)| rest.to_owned());
    assert_eq!(later, format!("{newer}new {second}\nnew 6 {JOINED}\n"));
    Ok(())
}

#[cfg(windows)]
fn while_unremovable(file: &Path, act: impl FnOnce() -> Tested) -> Tested {
    let held = xtask::holds::shared(file)?;
    act()?;
    drop(held);
    Ok(())
}

#[cfg(unix)]
fn while_unremovable(file: &Path, act: impl FnOnce() -> Tested) -> Tested {
    use std::os::unix::fs::PermissionsExt;
    let folder = file.parent().unwrap_or(file);
    fs::set_permissions(folder, fs::Permissions::from_mode(0o555))?;
    act()?;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[test]
fn a_record_that_cannot_be_removed_holds_back_no_news_and_is_told_once() -> Tested {
    let own = Repository::new()?;
    missed(&own, 1..2)?;
    let folder = own.path(".git/sift-guard/unlooked");
    let name = fs::read_dir(&folder)?.next().ok_or("a record is there")??.file_name();
    let file = folder.join(&name);
    let place = own.place(&format!(".git/sift-guard/unlooked/{}", name.to_string_lossy()));
    while_unremovable(&file, || {
        let stuck = format!("{place}: {STUCK}: {}", crate::failure(fs::remove_file(&file)));
        let change = blamed(&own, "a")?;
        assert_eq!(read(&own), news(&[change, unseen("b001", "a made-up reason"), stuck.clone()]));
        for _ in 0..2 {
            assert_eq!(read(&own), news(std::slice::from_ref(&stuck)));
        }
        Ok(())
    })?;
    assert_eq!((read(&own), waiting(&own)?), (Answer::Passed, 0));
    assert_eq!(read(&own), Answer::Passed);
    Ok(())
}

#[test]
fn a_damaged_entry_among_the_records_is_named_and_the_others_are_told() -> Tested {
    let own = Repository::new()?;
    let folder = own.path(".git/sift-guard/unlooked");
    fs::create_dir_all(folder.join("x"))?;
    missed(&own, 1..2)?;
    let change = blamed(&own, "a")?;
    let entry = own.place(".git/sift-guard/unlooked/x");
    let damaged = format!("{entry}: {UNUSABLE}: {}", crate::failure(fs::read(folder.join("x"))));
    assert_eq!(read(&own), news(&[change, unseen("b001", "a made-up reason"), damaged.clone()]));
    assert_eq!(read(&own), news(&[damaged]));
    fs::remove_dir_all(&folder)?;
    fs::write(&folder, "no folder")?;
    let second = blamed(&own, "c")?;
    let place = own.place(".git/sift-guard/unlooked");
    let whole = format!("{place}: {UNUSABLE}: {}", crate::failure(fs::read_dir(&folder)));
    assert_eq!(read(&own), news(&[second, whole]));
    fs::remove_file(&folder)?;
    assert_eq!(read(&own), Answer::Passed);
    Ok(())
}

#[test]
fn a_folder_in_place_of_the_faults_is_named_and_the_records_beside_it_are_told_in_parts() -> Tested {
    let own = Repository::new()?;
    fs::create_dir(own.path(FAULTS))?;
    missed(&own, 0..9)?;
    let place = own.place(FAULTS);
    let damaged = format!("{place}: {UNUSABLE}: {}", crate::failure(fs::read(own.path(FAULTS))));
    let answers =
        [read(&own), read(&own)].map(|answer| if let Answer::Told(text) = answer { text } else { String::new() });
    let ended = json!(damaged).to_string();
    assert_eq!(answers.each_ref().map(|text| text.matches(LEFT_UNKNOWN).count()), [8, 1]);
    assert_eq!(answers.iter().filter(|text| text.contains(ended.trim_matches('"'))).count(), 2);
    assert_eq!(read(&own), news(&[damaged]));
    fs::remove_dir(own.path(FAULTS))?;
    assert_eq!(read(&own), Answer::Passed);
    Ok(())
}

#[test]
fn an_emptied_note_is_one_that_cannot_be_read_and_the_call_is_told() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    for note in fs::read_dir(own.path(".git/sift-guard/calls"))? {
        fs::write(note?.path(), "")?;
    }
    own.put("one/AGENTS.md", "changed")?;
    assert_eq!(own.ended("a", "1"), Answer::Refused(format!("{UNLOOKED_AFTER}: {UNREADABLE_NOTE}")));
    assert_told_once(&own, UNREADABLE_NOTE);
    Ok(())
}
