use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::scope;

use sift_convert::ConvertFault;
use sift_core::held::locked;
use sift_testkit::clock::until;
use sift_testkit::drawer::DrawLot;

use crate::nested::Tested;
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, ended, held, left_unread, listed, pages_of, reading_rig, refusals, stored,
    sum, texts, texts_of,
};
use crate::reading_space::lists_picture;
use crate::staged::Staged;

const CHANGING: u64 = 40;
const OTHERWISE: &str = "is drawn otherwise each time, so no page can be read from it";

pub(crate) fn hold_drawn(rig: &ReadingRig, scans: &[(&str, u32)]) -> Tested {
    rig.line.outliner.seam().crowd();
    let listed = || scans.iter().all(|(name, pages)| lists_picture(rig, name, *pages).is_ok_and(|listed| listed));
    scope(|scope| {
        let reading = begun(scope, rig);
        until(|| listed() || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    rig.line.recall().end();
    rig.line.outliner.seam().relieve();
    assert_eq!(held(rig)?.len(), scans.len());
    Ok(())
}

fn drawn_and_held(places: usize, pages: u32) -> Tested<ReadingRig> {
    let rig = reading_rig(places)?;
    rig.scanned("a.aa", pages)?;
    hold_drawn(&rig, &[("a.aa", pages)])?;
    Ok(rig)
}

fn as_one_of(file: &str) -> DrawLot {
    DrawLot::Like { file: file.to_owned(), number: 1 }
}

#[test]
fn a_held_scan_is_drawn_again_eight_pages_to_a_request_and_a_picture_that_two_pages_show_once() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 20)?;
    rig.drawer.page("a.aa", 2, as_one_of("a.aa"));
    hold_drawn(&rig, &[("a.aa", 20)])?;
    let drawn = rig.drawer.calls().len();
    assert_eq!(rig.read()?.reading.entered, all(20));
    let calls: Vec<Vec<u32>> = rig.drawer.calls().into_iter().skip(drawn).map(|call| call.pages).collect();
    let once = std::iter::once(1).chain(3..=20).collect::<Vec<u32>>();
    assert_eq!((calls.iter().map(Vec::len).max(), calls.concat()), (Some(8), once));
    Ok(())
}

#[test]
fn a_page_that_is_no_longer_drawn_as_it_was_is_refused_with_the_reason_and_the_others_are_read() -> Tested {
    let rig = drawn_and_held(1, 4)?;
    rig.readable("b.aa", 1)?;
    rig.drawer.page("a.aa", 2, as_one_of("b.aa"));
    rig.drawer.page("a.aa", 3, DrawLot::Blank);
    rig.drawer.page("a.aa", 4, DrawLot::Undrawn("is damaged".to_owned()));
    let entered = rig.read()?.reading.entered;
    assert_eq!((entered.read, entered.refused, texts(&rig, "a.aa")?), (1, 3, texts_of("a.aa", [1])));
    assert_eq!(
        refusals(&rig, "a.aa")?,
        [format!("2: {OTHERWISE}"), format!("3: {OTHERWISE}"), "4: is damaged".to_owned()]
    );
    Ok(())
}

#[test]
fn a_page_that_is_no_longer_drawn_as_it_was_is_read_where_another_file_shows_its_picture() -> Tested {
    let rig = ReadingRig { side_by_side: 2, ..drawn_and_held(1, 1)? };
    rig.scanned("b.aa", 1)?;
    rig.drawer.page("b.aa", 1, as_one_of("a.aa"));
    rig.drawer.page("a.aa", 1, as_one_of("c.aa"));
    rig.holding("a.aa", &[1])?;
    let drawn = rig.drawer.given();
    let (begun_again, model) = (Arc::new(AtomicBool::new(false)), Arc::clone(rig.line.fake()));
    let began = Arc::clone(&begun_again);
    rig.drawer.at_page(
        "a.aa",
        1,
        Box::new(move || {
            began.store(true, Ordering::SeqCst);
            until(|| !model.asked(0).is_empty());
        }),
    );
    let source = Staged::over(&rig.kit.tree)
        .before_reading("b.aa", Box::new(move || until(|| begun_again.load(Ordering::SeqCst))));
    let report = scope(|scope| {
        let reading = scope.spawn(|| rig.read_from(Arc::new(source)).map_err(|failure| failure.to_string()));
        until(|| rig.drawer.given() == drawn + 2 || reading.is_finished());
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!((report.reading.entered, asked(&rig)), (all(2), pages_of("a.aa", [1])));
    assert_eq!((texts(&rig, "a.aa")?, texts(&rig, "b.aa")?), (texts_of("a.aa", [1]), texts_of("a.aa", [1])));
    Ok(())
}

#[test]
fn pages_that_wait_for_the_model_are_dropped_with_their_file_and_read_where_another_shows_them() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 10)?;
    rig.scanned("b.aa", 9)?;
    rig.scanned("c.aa", 12)?;
    rig.drawer.page("b.aa", 1, as_one_of("a.aa"));
    rig.line.outliner.seam().crowd();
    let tree = Arc::clone(&rig.kit.tree);
    rig.drawer.at_page("a.aa", 8, Box::new(move || tree.put("a.aa", "other bytes, half written")));
    let given = |least: u64| {
        let drawer = Arc::clone(&rig.drawer);
        Box::new(move || until(|| drawer.given() >= least))
    };
    let source = Staged::over(&rig.kit.tree).before_reading("a.aa", given(9)).before_reading("c.aa", given(9 + 8));
    let report = scope(|scope| {
        let reading = scope.spawn(|| rig.read_from(Arc::new(source)).map_err(|failure| failure.to_string()));
        until(|| listed(&rig) == sum(3, 31) && rig.drawer.given() == 9 + 8 + 12 || reading.is_finished());
        rig.line.outliner.seam().relieve();
        ended(reading)
    })?;
    assert_eq!((report.reading.entered, held(&rig)?), (all(21), vec!["a.aa".to_owned()]));
    assert_eq!(report.reading.left, left_unread("a.aa", "changed while it was read: sync again"));
    assert_eq!(asked(&rig).len(), 21, "no page of the file that changed is asked for by itself");
    Ok(())
}

#[test]
fn each_scan_that_changes_while_it_is_drawn_is_named_and_counted_once() -> Tested {
    let rig = reading_rig(1)?;
    let names: Vec<String> = (0..CHANGING).map(|number| format!("scan{number:02}.aa")).collect();
    for name in &names {
        rig.scanned(name, 1)?;
        let (tree, own) = (Arc::clone(&rig.kit.tree), name.clone());
        rig.drawer.page(name, 1, DrawLot::StopsOnce(ConvertFault::Ended("the convert worker ended".to_owned())));
        rig.drawer.at_page(name, 1, Box::new(move || tree.put(&own, "other bytes, half written")));
    }
    let told = rig.read()?.reading;
    assert_eq!((told.left.count, told.held), (CHANGING, back(CHANGING, CHANGING)));
    assert_eq!(held(&rig)?, names);
    Ok(())
}

#[test]
fn what_was_read_of_a_drawn_scan_is_kept_when_its_file_changes_before_its_last_pages_are_drawn_again() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 8)?;
    for number in 2..=8 {
        rig.drawer.page("a.aa", number, DrawLot::Large);
    }
    rig.line.outliner.seam().crowd();
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(1, 8) && rig.drawer.given() == 8 || reading.is_finished());
        rig.kit.tree.put("a.aa", "other bytes, half written");
        rig.line.outliner.seam().relieve();
        ended(reading)
    })?;
    assert_eq!(report.reading.left, left_unread("a.aa", "changed while it was read: sync again"));
    assert_eq!((held(&rig)?, stored(&rig, "a.aa", [1])?.len()), (vec!["a.aa".to_owned()], 1));
    assert_eq!(locked(&rig.settled).len(), 1);
    Ok(())
}
