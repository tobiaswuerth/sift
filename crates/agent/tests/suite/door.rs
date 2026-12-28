use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_agent::door::{AGENT_DOOR, AgentDoor, announce, clear, end, found, withdraw};
use sift_core::time::{Clock, Deadline};
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::stream::{receive, send};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, fail_a_read, refuse_a_read, refuse_a_removal};

const FOLDER: &str = "user";

fn memory() -> Memory {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    Memory::from(clock)
}

fn deadline() -> Deadline {
    Deadline::within(&Still::default(), Duration::from_secs(1))
}

fn door() -> AgentDoor {
    AgentDoor { address: "127.0.0.1:4000".to_owned(), token: "amber-token".to_owned(), listens: None }
}

fn assert_found(files: &dyn Files, expected: Option<AgentDoor>) {
    assert_eq!(found(files, Path::new(FOLDER), deadline()).ok(), Some(expected));
}

#[test]
fn a_door_that_was_announced_is_found_as_it_was() {
    let files = memory();
    assert_eq!(announce(&files, Path::new(FOLDER), &door()).ok(), Some(()));
    assert_found(&files, Some(door()));
}

#[test]
fn a_new_announcement_replaces_the_old_door() {
    let files = memory();
    assert_eq!(announce(&files, Path::new(FOLDER), &door()).ok(), Some(()));
    let newer = AgentDoor { address: "127.0.0.1:4001".to_owned(), token: "cedar".to_owned(), listens: None };
    assert_eq!(announce(&files, Path::new(FOLDER), &newer).ok(), Some(()));
    assert_found(&files, Some(newer));
}

#[test]
fn a_folder_without_a_door_file_has_no_door() {
    assert_found(&memory(), None);
}

#[test]
fn a_door_file_without_a_token_line_or_empty_is_no_door() {
    for damaged in ["127.0.0.1:4000\n", "", "\n\n   \n"] {
        let files = memory();
        let path = Path::new(FOLDER).join(AGENT_DOOR);
        assert_eq!(files.write(&path, damaged.as_bytes()).ok(), Some(()));
        assert_found(&files, None);
    }
}

#[test]
fn blank_lines_and_padding_in_a_door_file_are_passed_over() {
    let files = memory();
    let path = Path::new(FOLDER).join(AGENT_DOOR);
    assert_eq!(files.write(&path, b"\n  127.0.0.1:4000  \r\n\r\n amber-token \n").ok(), Some(()));
    assert_found(&files, Some(door()));
}

#[test]
fn a_door_that_is_withdrawn_is_gone_and_withdrawing_it_again_is_fine() {
    let files = memory();
    assert_eq!(announce(&files, Path::new(FOLDER), &door()).ok(), Some(()));
    assert_eq!(withdraw(&files, Path::new(FOLDER)).ok(), Some(()));
    assert_found(&files, None);
    assert_eq!(withdraw(&files, Path::new(FOLDER)).ok(), Some(()));
}

#[test]
fn a_draft_that_a_kill_left_behind_does_not_stop_the_next_announcement() {
    let files = memory();
    let draft = Path::new(FOLDER).join("agent.door.new");
    assert_eq!(files.write(&draft, b"half").ok(), Some(()));
    assert_eq!(announce(&files, Path::new(FOLDER), &door()).ok(), Some(()));
    assert_found(&files, Some(door()));
}

#[test]
fn clearing_a_file_that_is_not_there_is_fine() {
    let files = memory();
    assert_eq!(clear(&files, &Path::new(FOLDER).join(AGENT_DOOR)).ok(), Some(()));
}

#[test]
fn asking_an_agent_to_end_sends_its_token_and_tells_why_it_refused() {
    let mut said = Vec::new();
    let refusal = AgentTold::Refused { call: 0, reason: "not yours".to_owned() };
    let mut answer = Vec::new();
    assert_eq!(send(&mut answer, &refusal).map_err(|error| error.kind()), Ok(()));
    let told = end(&mut said, &mut answer.as_slice(), "amber-token");
    assert_eq!(told.ok(), Some(Some("not yours".to_owned())));
    let asked = receive::<EngineAsk>(&mut said.as_slice()).ok().flatten();
    assert_eq!(asked, Some(EngineAsk::Close { token: "amber-token".to_owned() }));
}

#[test]
fn an_agent_that_closes_the_link_without_a_word_refused_nothing() {
    let told = end(&mut Vec::new(), &mut [].as_slice(), "amber-token");
    assert_eq!(told.ok(), Some(None));
}

#[test]
fn a_door_that_vanishes_between_being_measured_and_being_read_is_no_door() {
    let files = memory();
    assert_eq!(announce(&files, Path::new(FOLDER), &door()).ok(), Some(()));
    fail_a_read(&files.faults, AGENT_DOOR, Failure::Missing(Path::new(FOLDER).join(AGENT_DOOR)));
    assert_found(&files, None);
}

#[test]
fn the_address_that_an_agent_listens_at_is_the_third_line_of_its_door_file() -> Result<(), Failure> {
    let files = memory();
    let listening = AgentDoor { listens: Some("198.51.100.7:4100".to_owned()), ..door() };
    announce(&files, Path::new(FOLDER), &listening)?;
    assert_found(&files, Some(listening));
    let written = files.read(&Path::new(FOLDER).join(AGENT_DOOR), 0, 45, deadline())?;
    assert_eq!(written, b"127.0.0.1:4000\namber-token\n198.51.100.7:4100\n");
    Ok(())
}

#[test]
fn a_door_file_that_cannot_be_looked_at_or_read_is_told_and_not_taken_for_none() -> Result<(), Failure> {
    let files = memory();
    announce(&files, Path::new(FOLDER), &door())?;
    refuse_a_read(&files.faults, AGENT_DOOR);
    let unread = found(&files, Path::new(FOLDER), deadline()).err();
    assert!(matches!(unread, Some(Failure::Refused { path, .. }) if path.ends_with(AGENT_DOOR)));
    files.faults.crash_at(files.faults.changes());
    assert!(files.settle(Path::new(FOLDER)).is_err_and(|_| files.faults.crashed()));
    let unmeasured = found(&files, Path::new(FOLDER), deadline()).err();
    assert!(matches!(unmeasured, Some(Failure::Refused { path, .. }) if path.ends_with(AGENT_DOOR)));
    Ok(())
}

#[test]
fn a_door_that_cannot_be_withdrawn_is_told() -> Result<(), Failure> {
    let files = memory();
    announce(&files, Path::new(FOLDER), &door())?;
    let held = || Failure::Owned(Path::new(FOLDER).join(AGENT_DOOR));
    refuse_a_removal(&files.faults, AGENT_DOOR, held());
    let kept = withdraw(&files, Path::new(FOLDER)).err().map(|failure| failure.to_string());
    assert_eq!(kept, Some(held().to_string()));
    assert_found(&files, Some(door()));
    Ok(())
}
