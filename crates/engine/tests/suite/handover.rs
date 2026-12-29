use sift_engine::handover::{MOST_ROUNDS_KEPT, RoundEnd, RoundEnds, RoundTold, completed};
use sift_engine::page_reply::PagesTold;
use sift_engine::reply::{SyncPhase, Synced};
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::report::{Dropped, LongFile, Loss, MOST_NAMED, NamedFiles, Skipped};
use sift_sync::{EnteredLate, HeldBack, PagesEntered};

fn numbered(number: usize) -> Synced {
    Synced { name: format!("round {number}"), ..Synced::default() }
}

fn told(synced: Synced) -> RoundTold {
    RoundTold { synced, late: EnteredLate::default(), counted: true }
}

fn named(files: std::ops::Range<usize>) -> Vec<Skipped> {
    files.map(|number| Skipped { path: format!("n{number}.md"), reason: "no number".to_owned() }).collect()
}

fn paged(read: u64) -> PagesTold {
    PagesTold { entered: PagesEntered { read, cut: read, refused: read }, ..PagesTold::default() }
}

#[test]
fn the_ends_of_the_last_rounds_are_kept_and_that_of_the_last_one_that_did_not_give_way() {
    let mut ends = RoundEnds::default();
    ends.note(1, RoundEnd::Settled(told(numbered(1))));
    ends.note(2, RoundEnd::Settled(told(numbered(2))));
    for (round, number) in (3..).zip(3..MOST_ROUNDS_KEPT + 9) {
        ends.note(round, RoundEnd::PassedOn(told(numbered(number))));
    }
    let kept: Vec<u64> = (1..100).filter(|round| ends.of(*round).is_some()).collect();
    let newest: Vec<u64> = (10..).take(MOST_ROUNDS_KEPT - 1).collect();
    assert_eq!(kept, [vec![2], newest].concat());
    assert_eq!(ends.last(), Some(&numbered(2)));
}

#[test]
fn a_report_is_completed_by_what_later_rounds_did_for_whoever_waits_through_them() {
    let own = Synced {
        name: "notes".to_owned(),
        phase: SyncPhase::Meaning,
        added: 3,
        pages: paged(2),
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
        pages: PagesTold { taken_up: true, ..paged(3) },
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
        added: 12,
        pages: PagesTold { taken_up: true, ..paged(5) },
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
    let late = EnteredLate { added: 2, changed: 1, passages: 6 };
    let wanted = Synced { added: 5, changed: 1, passages: 6, ..wanted };
    assert_eq!(completed(None, told(later.clone())), later);
    assert_eq!(completed(Some(own), RoundTold { late, ..told(later) }), wanted);
}

#[test]
fn whoever_waited_through_a_later_sync_hears_what_failed_there_and_of_its_files_only_those_held_before() {
    let failed = |path: &str| vec![Skipped { path: path.to_owned(), reason: "is encrypted".to_owned() }];
    let own = Synced { added: 3, changed: 1, passages: 30, unchanged: 6, removed: 1, ..numbered(1) };
    let own = Synced { failed: failed("mended.pdf"), failures: 1, ..own };
    let later = Synced { added: 9, changed: 2, passages: 5, unchanged: 8, removed: 2, ..numbered(1) };
    let later = Synced { failed: failed("new.pdf"), failures: 4, skipped: 5, losses: 6, dropped: 7, ..later };
    let late = EnteredLate { added: 1, changed: 1, passages: 4 };
    let standing = Synced { failed: failed("new.pdf"), failures: 4, skipped: 5, losses: 6, dropped: 7, ..own.clone() };
    let wanted = Synced { added: 4, changed: 2, passages: 34, removed: 3, ..standing };
    assert_eq!(completed(Some(own.clone()), RoundTold { late, ..told(later) }), wanted);
    let uncounted = RoundTold { synced: numbered(1), ..RoundTold::default() };
    assert_eq!(completed(Some(own.clone()), uncounted), own, "a sync that has counted nothing yet changes nothing");
}

fn skips(paths: &[&str]) -> Vec<Skipped> {
    paths
        .iter()
        .map(|path| Skipped { path: (*path).to_owned(), reason: "its front matter is broken".to_owned() })
        .collect()
}

fn lost_with(files: &[&str]) -> NamedFiles {
    NamedFiles {
        count: u64::try_from(files.len()).unwrap_or_default(),
        named: files.iter().map(|file| (*file).to_owned()).collect(),
    }
}

fn warned(paths: &[&str]) -> Synced {
    let dropped = |path: &&str| Dropped { path: (*path).to_owned(), field: "tide".to_owned() };
    let long = |path: &&str| LongFile { path: (*path).to_owned(), turns: 9 };
    let lost = |path: &&str| Loss { path: (*path).to_owned(), reason: "is damaged".to_owned() };
    let count = u64::try_from(paths.len()).unwrap_or_default();
    Synced {
        skipped: count,
        skipped_files: skips(paths),
        dropped: count.saturating_add(5),
        dropped_fields: paths.iter().map(dropped).collect(),
        long_files: paths.iter().map(long).collect(),
        lost: paths.iter().map(lost).collect(),
        losses: count,
        pages: PagesTold { lost_readings: lost_with(paths), ..PagesTold::default() },
        ..numbered(1)
    }
}

#[test]
fn whoever_waited_through_a_later_sync_hears_the_warnings_of_both_and_none_of_them_twice() {
    let later = Synced { dropped: 8, ..warned(&["b.md", "c.md"]) };
    let both = completed(Some(warned(&["a.md", "b.md"])), told(later));
    let wanted = Synced { dropped: 8, ..warned(&["a.md", "b.md", "c.md"]) };
    assert_eq!(both, wanted);
}

#[test]
fn warnings_of_more_files_than_are_named_are_counted_at_least_as_often_as_one_sync_met_them() {
    let of = |files: std::ops::Range<usize>, skipped| Synced { skipped, skipped_files: named(files), ..numbered(1) };
    let again = completed(Some(of(0..MOST_NAMED, 500)), told(of(0..MOST_NAMED, 501)));
    assert_eq!((again.skipped, again.skipped_files.len()), (501, MOST_NAMED), "each sync met the same files");
    let others = completed(Some(of(0..MOST_NAMED, 500)), told(of(200..203, 3)));
    assert_eq!((others.skipped, others.skipped_files.len()), (503, MOST_NAMED), "the later one met others");
}

#[test]
fn a_later_sync_that_has_counted_nothing_leaves_what_is_held_and_says_only_that_it_goes_on() {
    let held = HeldBack { documents: 2, pages_left: 7 };
    let own = Synced { pages: PagesTold { held, ..paged(3) }, ..warned(&["a.md"]) };
    let taking = Synced { pages: PagesTold { taken_up: true, ..PagesTold::default() }, ..numbered(1) };
    let wanted = Synced { pages: PagesTold { taken_up: true, ..own.pages.clone() }, ..own.clone() };
    assert_eq!(completed(Some(own), RoundTold { synced: taking, ..RoundTold::default() }), wanted);
}
