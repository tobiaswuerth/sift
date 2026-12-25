use sift_engine::handover::{MOST_ROUNDS_KEPT, RoundEnd, RoundEnds, completed};
use sift_engine::reply::{SyncPhase, Synced};
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::report::Skipped;

fn numbered(number: usize) -> Synced {
    Synced { name: format!("round {number}"), ..Synced::default() }
}

fn named(files: std::ops::Range<usize>) -> Vec<Skipped> {
    files.map(|number| Skipped { path: format!("n{number}.md"), reason: "no number".to_owned() }).collect()
}

#[test]
fn the_ends_of_the_last_rounds_are_kept_and_that_of_the_last_one_that_did_not_give_way() {
    let mut ends = RoundEnds::default();
    ends.note(1, RoundEnd::Settled(numbered(1)));
    ends.note(2, RoundEnd::Settled(numbered(2)));
    for (round, number) in (3..).zip(3..MOST_ROUNDS_KEPT + 9) {
        ends.note(round, RoundEnd::PassedOn(numbered(number)));
    }
    let kept: Vec<u64> = (1..100).filter(|round| ends.of(*round).is_some()).collect();
    let newest: Vec<u64> = (10..).take(MOST_ROUNDS_KEPT - 1).collect();
    assert_eq!(kept, [vec![2], newest].concat());
    assert_eq!(ends.last(), Some(&numbered(2)));
}

#[test]
fn a_report_is_completed_by_what_a_later_round_did_for_the_meaning_and_keeps_its_own_counts() {
    let own = Synced {
        name: "notes".to_owned(),
        phase: SyncPhase::Meaning,
        added: 3,
        encoded: 5,
        restarts: 1,
        retaken: 4,
        numberless: 60,
        numberless_files: named(0..60),
        note: Some("runs on cpu".to_owned()),
        fault: Some("merging: the disk refuses".to_owned()),
        elapsed_ms: 40,
        ..Synced::default()
    };
    let later = Synced {
        phase: SyncPhase::Done,
        added: 9,
        encoded: 7,
        restarts: 2,
        retaken: 5,
        numberless: 70,
        numberless_files: named(60..130),
        note: Some("runs on cpu; a merge waits".to_owned()),
        fault: Some("merging: the disk refuses; clearing: it is full".to_owned()),
        elapsed_ms: 2,
        ..own.clone()
    };
    let wanted = Synced {
        phase: SyncPhase::Done,
        encoded: 12,
        restarts: 3,
        retaken: 9,
        numberless: 130,
        numberless_files: named(0..MOST_NUMBERLESS),
        note: later.note.clone(),
        fault: later.fault.clone(),
        elapsed_ms: 42,
        ..own.clone()
    };
    assert_eq!(completed(None, later.clone()), later);
    assert_eq!(completed(Some(own), later), wanted);
}
