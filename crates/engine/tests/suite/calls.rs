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
fn a_sync_and_a_load_wait_for_their_patience_and_a_search_for_its_deadline_others_for_nothing() {
    let search = |deadline| {
        Call::Search(Searched {
            queries: vec!["x".to_owned()],
            filter: None,
            collections: Vec::new(),
            size: 1,
            compact: false,
            fields: Vec::new(),
            deadline,
            timed: false,
        })
    };
    let sync = Call::Sync(Syncing { collections: Vec::new(), wait: Wait::Nothing, patience: Duration::from_secs(7) });
    let read = Call::Read(Reading { pointers: Vec::new(), size: 1, shape: View::Lines, fields: Vec::new() });
    assert_eq!(sync.patience(), Duration::from_secs(7));
    assert_eq!(Call::Load(Duration::from_secs(9)).patience(), Duration::from_secs(9));
    assert_eq!(search(Some(Duration::from_secs(3))).patience(), Duration::from_secs(3));
    assert_eq!(search(None).patience(), Duration::ZERO);
    let others = [read.patience(), Call::Collections.patience(), Call::Status.patience(), Call::Stop.patience()];
    assert_eq!(others, [Duration::ZERO; 4]);
}
