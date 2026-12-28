use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::scope;

use sift_sync::PagesReport;
use sift_testkit::clock::until;
use sift_testkit::drawer::DrawLot;
use sift_testkit::reader::{PageLot, whole};

use crate::nested::Tested;
use crate::reading_blame::Watched;
use crate::reading_ends::{begun, ended};
use crate::reading_rig::{ReadingRig, pages_of};

const ON_THE_TRAY: u32 = 1_024;
const AT_THE_DESK: u32 = 1_024;

fn drawn_by_now(rig: &ReadingRig) -> [u64; 2] {
    [rig.drawer.given(), rig.drawer.offered()]
}

fn one_waits_behind(given: u32) -> [u64; 2] {
    [u64::from(given), u64::from(given) + 1]
}

fn all_read(pages: u32) -> PagesReport {
    PagesReport { read: u64::from(pages), ..PagesReport::default() }
}

#[test]
fn drawing_waits_once_a_thousand_blank_pages_wait_for_the_model() -> Tested {
    let (at_the_model, pages) = (2, ON_THE_TRAY + 100);
    let watched = Watched::holding(pages, &[1, 2])?;
    let rig = &watched.rig;
    for number in 3..=pages {
        rig.drawer.page("a.aa", number, DrawLot::Blank);
    }
    let mut drawn = [0; 2];
    let told = scope(|scope| {
        let reading = begun(scope, rig);
        until(|| rig.drawer.offered() > u64::from(at_the_model + ON_THE_TRAY));
        watched.look_on();
        drawn = drawn_by_now(rig);
        rig.line.let_go("a.aa", 1);
        rig.line.let_go("a.aa", 2);
        ended(reading)
    })?;
    assert_eq!(drawn, one_waits_behind(at_the_model + ON_THE_TRAY));
    assert_eq!((told, rig.asked()), (all_read(pages), pages_of("a.aa", [1, 2])));
    Ok(())
}

#[test]
fn a_thousand_pages_at_most_gather_on_one_picture_and_all_are_read_when_its_first_reading_fails() -> Tested {
    let pages = AT_THE_DESK + ON_THE_TRAY + 20;
    let watched = Watched::holding(pages, &[1])?;
    let rig = &watched.rig;
    for number in 2..=pages {
        rig.drawer.page("a.aa", number, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
    }
    let mut drawn = [0; 2];
    let told = scope(|scope| {
        let reading = begun(scope, rig);
        until(|| rig.drawer.offered() > u64::from(AT_THE_DESK + ON_THE_TRAY));
        watched.look_on();
        drawn = drawn_by_now(rig);
        let worded = || rig.lot("a.aa", 1, PageLot::Read(whole("marl"))).map_err(|failure| failure.to_string());
        rig.line.end_after(worded)?;
        ended(reading)
    })?;
    assert_eq!(drawn, one_waits_behind(AT_THE_DESK + ON_THE_TRAY));
    assert_eq!((told, rig.asked()), (all_read(pages), pages_of("a.aa", [1, 1])));
    Ok(())
}

#[test]
fn pages_that_wait_for_another_try_leave_less_room_for_newly_drawn_ones() -> Tested {
    let (alike, pages) = (600, 600 + ON_THE_TRAY + 100);
    let own = [alike + 1, alike + 2, alike + 3];
    let watched = Watched::holding(pages, &[&[1], own.as_slice()].concat())?;
    let rig = &watched.rig;
    for number in 2..=alike {
        rig.drawer.page("a.aa", number, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
    }
    for number in alike + 4..=pages {
        rig.drawer.page("a.aa", number, DrawLot::Blank);
    }
    let (mut drawn, mut asked) = ([[0; 2]; 2], Vec::new());
    let told = scope(|scope| {
        let reading = begun(scope, rig);
        until(|| rig.drawer.offered() > u64::from(alike + 1 + ON_THE_TRAY));
        watched.look_on();
        let before = drawn_by_now(rig);
        let worded = || {
            let marl = |number| rig.lot("a.aa", number, PageLot::Read(whole("marl")));
            [1, alike + 1].into_iter().try_for_each(marl).map_err(|failure| failure.to_string())
        };
        rig.line.end_after(worded)?;
        asked = rig.line.fake().asked(4);
        watched.look_on();
        drawn = [before, drawn_by_now(rig)];
        rig.line.let_go("a.aa", alike + 2);
        rig.line.let_go("a.aa", alike + 3);
        ended(reading)
    })?;
    assert_eq!(asked, pages_of("a.aa", [1, alike + 1, alike + 2, alike + 3]));
    assert_eq!(drawn, [one_waits_behind(alike + 1 + ON_THE_TRAY); 2]);
    assert_eq!(told, all_read(pages));
    Ok(())
}

#[test]
fn a_page_that_is_drawn_for_another_try_gives_its_room_back() -> Tested {
    let pages = ON_THE_TRAY + 100;
    let watched = Watched::holding(pages, &[1, 2, 3])?;
    let (rig, drawn_on) = (&watched.rig, Arc::new(AtomicBool::new(false)));
    for number in 4..=pages {
        rig.drawer.page("a.aa", number, DrawLot::Blank);
    }
    let gate = Arc::clone(&drawn_on);
    rig.drawer.at_page("a.aa", 2, Box::new(move || until(|| gate.load(Ordering::SeqCst))));
    let mut drawn = [0; 2];
    let told = scope(|scope| {
        let reading = begun(scope, rig);
        assert_eq!(rig.line.fake().asked(1).len(), 1);
        let worded = || rig.lot("a.aa", 1, PageLot::Read(whole("marl"))).map_err(|failure| failure.to_string());
        rig.line.end_after(worded)?;
        watched.look_on();
        drawn_on.store(true, Ordering::SeqCst);
        until(|| rig.drawer.offered() > u64::from(ON_THE_TRAY));
        watched.look_on();
        drawn = drawn_by_now(rig);
        rig.line.let_go("a.aa", 2);
        rig.line.let_go("a.aa", 3);
        ended(reading)
    })?;
    assert_eq!(drawn, one_waits_behind(3 + ON_THE_TRAY));
    assert_eq!((told, rig.asked()), (all_read(pages), pages_of("a.aa", [1, 2, 3, 1])));
    Ok(())
}
