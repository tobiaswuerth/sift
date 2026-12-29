use std::time::Duration;

use sift_engine::call::{Call, Reading, Searched, Syncing, View, Wait};

use crate::rig::{reading, searching, syncing};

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

#[test]
fn a_sync_and_a_load_wait_for_their_patience_and_a_search_and_the_others_for_nothing() {
    let search = Call::Search(Searched {
        queries: vec!["x".to_owned()],
        filter: None,
        collections: Vec::new(),
        size: 1,
        compact: false,
        fields: Vec::new(),
        timed: false,
    });
    let sync = Call::Sync(Syncing {
        collections: Vec::new(),
        wait: Wait::Nothing,
        patience: Duration::from_secs(7),
        left_out: sift_engine::call::LeftOutPassages::Stay,
    });
    let read = Call::Read(Reading { pointers: Vec::new(), size: 1, shape: View::Lines, fields: Vec::new() });
    assert_eq!(sync.patience(), Duration::from_secs(7));
    assert_eq!(Call::Load(Duration::from_secs(9)).patience(), Duration::from_secs(9));
    let others = [
        search.patience(),
        read.patience(),
        Call::Collections.patience(),
        Call::Status.patience(),
        Call::Stop.patience(),
    ];
    assert_eq!(others, [Duration::ZERO; 5]);
}
