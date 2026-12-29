use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::scope;

use sift_testkit::clock::until;

use crate::nested::Tested;
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, ended, listed, pages_of, reading_rig, recalled, restarted, sorted, stored,
    sum, texts, texts_of,
};

const PAGES: u32 = 60;
const DRAWN: u32 = 32;
const CALLED_BACK: &str = "a sync was asked for";

fn long_scan() -> Tested<ReadingRig> {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", PAGES)?;
    Ok(rig)
}

fn read_so_far(rig: &ReadingRig) -> u32 {
    let read = stored(rig, "a.aa", 1..=PAGES).map_or(0, |read| read.len());
    u32::try_from(read).unwrap_or(u32::MAX)
}

fn assert_only_the_rest_is_drawn_and_asked(rig: &ReadingRig, kept: u32) -> Tested {
    let (before, windows) = (asked(rig).len(), rig.drawer.calls().len());
    assert_eq!(rig.read()?.reading.entered, all(PAGES.into()));
    let again = sorted(asked(rig).into_iter().skip(before).collect());
    assert_eq!(again, sorted(pages_of("a.aa", kept.saturating_add(1)..=PAGES)));
    let drawn = rig.drawer.calls().into_iter().skip(windows).flat_map(|call| call.pages);
    assert_eq!(drawn.collect::<Vec<u32>>(), (kept.saturating_add(1)..=PAGES).collect::<Vec<u32>>());
    assert_eq!(texts(rig, "a.aa")?, texts_of("a.aa", 1..=PAGES));
    Ok(())
}

#[test]
fn what_was_read_before_a_recall_in_the_middle_of_the_first_drawing_is_kept_and_only_the_rest_is_read() -> Tested {
    let rig = long_scan()?;
    let line = Arc::clone(&rig.line);
    rig.drawer.at_page("a.aa", DRAWN + 1, Box::new(move || until(|| line.recall().heeded())));
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| read_so_far(&rig) == DRAWN || reading.is_finished());
        rig.line.recall().begin(CALLED_BACK);
        ended(reading)
    })?;
    assert_eq!(told.reading.ended, Some(recalled()));
    assert_eq!((told.reading.held, listed(&rig)), (back(1, u64::from(PAGES - DRAWN)), sum(1, PAGES.into())));
    rig.line.recall().end();
    assert_only_the_rest_is_drawn_and_asked(&rig, DRAWN)
}

#[test]
fn what_was_read_before_a_kill_in_the_middle_of_the_first_drawing_is_kept_and_only_the_rest_is_read() -> Tested {
    let rig = long_scan()?;
    let (killed, faults) = (Arc::new(AtomicBool::new(false)), &rig.kit.files.faults);
    let gone = Arc::clone(&killed);
    rig.drawer.at_page("a.aa", DRAWN + 1, Box::new(move || until(|| gone.load(Ordering::SeqCst))));
    let read = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| read_so_far(&rig) == DRAWN || reading.is_finished());
        faults.crash_at(faults.changes());
        killed.store(true, Ordering::SeqCst);
        ended(reading)
    });
    assert_eq!(
        read.err().map(|failure| failure.ends_with("the process crashed")),
        Some(true),
        "the store failed as if the process had ended"
    );
    let rig = restarted(rig)?;
    assert_eq!((read_so_far(&rig), listed(&rig)), (DRAWN, sum(1, PAGES.into())));
    assert_only_the_rest_is_drawn_and_asked(&rig, DRAWN)
}
