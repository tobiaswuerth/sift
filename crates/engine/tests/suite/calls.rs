use std::time::Duration;

use sift_engine::call::Call;

use crate::rig::{Wait, reading, searching, syncing};

#[test]
fn every_call_names_itself() {
    let calls = [
        (searching(&["x"], &[], 10), "search"),
        (reading(&["a/b:1-2"], 10), "read"),
        (Call::Collections, "collections"),
        (syncing(&[], Wait::Words), "sync"),
        (Call::Load(Duration::ZERO), "load"),
        (Call::Status, "status"),
        (Call::Stop, "stop"),
    ];
    let names: Vec<&str> = calls.iter().map(|(call, _)| call.name()).collect();
    let wanted: Vec<&str> = calls.iter().map(|(_, name)| *name).collect();
    assert_eq!(names, wanted);
}
