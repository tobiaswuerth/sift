use std::sync::Arc;

use sift_convert::ConvertFault;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::page::PageEnd;
use sift_encode::WorkerFault;
use sift_store::records::{PageKey, PageOutcome, PageRecord};
use sift_sync::PagesReport;
use sift_testkit::clock::until;
use sift_testkit::drawer::{DrawLot, late};
use sift_testkit::pages::{PageRows, page_read};
use sift_testkit::reader::{PageLot, pictured, whole};

use crate::nested::Tested;
use crate::paged::{add_layer, row};
use crate::reading_ends::{begun, ended};
use crate::reading_rig::{ReadingRig, pages_of, reading_rig, texts_of};

const DRAW_LATE: &str = "the convert worker did not answer within 5 s: it is ended";
const HEAP: &str = "the convert worker ended: no memory is left";
const ENDED: &str = "the model worker ended";
const UNREACHED: &str = "the agent at host.example:7000 cannot be reached";
const PAGE_SIDE: u32 = 4;
const CONTROL_SIDE: u32 = 64;
const CROWDED_LOOKS: usize = 5;

fn report(read: u64, refused: u64) -> PagesReport {
    PagesReport { read, refused, ..PagesReport::default() }
}

fn rig(places: usize, pages: u32) -> Tested<ReadingRig> {
    let rig = reading_rig(places)?;
    rig.scanned("a.aa", pages)?;
    rig.kit.sync()?;
    Ok(rig)
}

fn heap() -> ConvertFault {
    ConvertFault::Ended(HEAP.to_owned())
}

#[test]
fn a_page_that_cannot_be_drawn_is_refused_with_its_reason_and_the_others_are_read() -> Tested {
    let rig = rig(2, 3)?;
    rig.drawer.page("a.aa", 1, DrawLot::Undrawn("is damaged".to_owned()));
    rig.drawer.page("a.aa", 3, DrawLot::Misshapen);
    assert_eq!(rig.read()?, report(1, 2));
    let expected = ["1 refused: is damaged", "2: a.aa text 2", "3 refused: was drawn as something that is no picture"];
    assert_eq!(rig.texts("a.aa")?, expected);
    assert_eq!((rig.drawer.opened(), rig.waiting()), (1, 0));
    assert_eq!(locked(&rig.heard).last().map(|heard| heard.read), Some(3));
    Ok(())
}

#[test]
fn seven_quick_pages_and_one_that_never_comes_give_seven_and_cost_that_page_alone() -> Tested {
    let rig = rig(8, 8)?;
    rig.drawer.page("a.aa", 4, DrawLot::Stops(late()));
    assert_eq!(rig.read()?, report(7, 1));
    let refused = format!("4 refused: {DRAW_LATE}");
    let expected = [texts_of("a.aa", 1..=3), vec![refused], texts_of("a.aa", 5..=8)].concat();
    assert_eq!(rig.texts("a.aa")?, expected);
    let windows: Vec<(String, Vec<u32>)> = rig.drawer.calls().into_iter().map(|call| (call.name, call.pages)).collect();
    let of_file = |pages: std::ops::RangeInclusive<u32>| ("a.aa".to_owned(), pages.collect::<Vec<u32>>());
    assert_eq!(windows, [of_file(1..=8), of_file(4..=8), ("control.bmp".to_owned(), vec![1]), of_file(5..=8)]);
    assert_eq!(rig.drawer.opened(), 3);
    Ok(())
}

#[test]
fn a_drawer_that_ends_once_costs_no_page() -> Tested {
    let rig = rig(2, 10)?;
    for (number, fault) in [(1, heap()), (2, late()), (9, ConvertFault::Untaken("took nothing".to_owned()))] {
        rig.drawer.page("a.aa", number, DrawLot::StopsOnce(fault));
    }
    assert_eq!(rig.read()?, report(10, 0));
    assert_eq!((rig.texts("a.aa")?, rig.drawer.opened()), (texts_of("a.aa", 1..=10), 4));
    Ok(())
}

#[test]
fn a_file_that_the_drawer_refuses_as_a_whole_costs_one_call_a_window() -> Tested {
    let rig = rig(1, 10)?;
    rig.drawer.refuse_file("a.aa", ConvertFault::Refused("is protected by a password".to_owned()));
    assert_eq!(rig.read()?, report(0, 10));
    let expected: Vec<String> =
        (1..=10).map(|number| format!("{number} refused: is protected by a password")).collect();
    assert_eq!(rig.texts("a.aa")?, expected);
    assert_eq!((rig.drawer.calls().len(), rig.drawer.opened(), rig.asked().len()), (2, 1, 0));
    Ok(())
}

#[test]
fn a_file_of_which_eight_pages_stop_the_drawer_is_left_at_that() -> Tested {
    let rig = rig(1, 40)?;
    for number in 2..=40 {
        rig.drawer.page("a.aa", number, DrawLot::Stops(heap()));
    }
    assert_eq!(rig.read()?, report(1, 39));
    let others = format!("is left out, as 8 pages of its file before it stopped the convert worker: {HEAP}");
    let stopped = (2..=9).map(|number| format!("{number} refused: {HEAP}"));
    let left_out = (10..=40).map(|number| format!("{number} refused: {others}"));
    let expected: Vec<String> = texts_of("a.aa", [1]).into_iter().chain(stopped).chain(left_out).collect();
    assert_eq!(rig.texts("a.aa")?, expected);
    assert_eq!(rig.drawer.opened(), 17);
    Ok(())
}

#[test]
fn without_a_drawer_no_page_is_read_and_all_go_on_waiting() -> Tested {
    let rig = rig(1, 3)?;
    rig.drawer.close(ConvertFault::Unreachable("sift-convert was not found".to_owned()));
    let ended = Some("no page is drawn: sift-convert was not found".to_owned());
    assert_eq!(rig.read()?, PagesReport { ended, ..PagesReport::default() });
    assert_eq!((rig.waiting(), rig.asked().len()), (3, 0));
    Ok(())
}

#[test]
fn a_drawer_that_goes_out_of_reach_keeps_what_was_read_before() -> Tested {
    let rig = rig(1, 3)?;
    rig.drawer.page("a.aa", 2, DrawLot::Stops(ConvertFault::Unreachable("the program is gone".to_owned())));
    let ended = Some("no page is drawn: the program is gone".to_owned());
    let told = rig.read()?;
    assert_eq!((told.ended, told.read + rig.waiting()), (ended, 3));
    Ok(())
}

#[test]
fn a_page_the_model_refuses_is_refused_and_tried_again_by_another_model_once_that_reads_anyway() -> Tested {
    let mut rig = rig(2, 3)?;
    rig.lot("a.aa", 2, PageLot::Refused)?;
    rig.drawer.page("a.aa", 3, DrawLot::Undrawn("is damaged".to_owned()));
    assert_eq!(rig.read()?, report(1, 2));
    let refused = "2 refused: the fake reader refuses this page".to_owned();
    let undrawn = "3 refused: is damaged".to_owned();
    let expected = [texts_of("a.aa", [1]), vec![refused, undrawn.clone()]].concat();
    assert_eq!(rig.texts("a.aa")?, expected);
    rig.lot("a.aa", 2, PageLot::Read(whole("a.aa text 2")))?;
    assert_eq!(rig.read()?, PagesReport::default());
    rig.scanned("b.aa", 1)?;
    rig.kit.sync()?;
    assert_eq!(rig.read()?, report(1, 0));
    assert_eq!(rig.texts("a.aa")?, expected);
    rig.model = ContentHash::of(b"another reading model");
    rig.scanned("c.aa", 1)?;
    rig.kit.sync()?;
    assert_eq!(rig.read()?, report(2, 0));
    assert_eq!(rig.texts("a.aa")?, [texts_of("a.aa", 1..=2), vec![undrawn]].concat());
    assert_eq!(rig.asked().last().cloned().into_iter().collect::<Vec<String>>(), pages_of("a.aa", [2]));
    assert_eq!(rig.drawer.calls().pop().map(|call| (call.name, call.pages)), Some(("a.aa".to_owned(), vec![2])));
    Ok(())
}

#[test]
fn a_refused_picture_of_a_page_does_not_have_the_page_that_was_read_read_again() -> Tested {
    let mut rig = rig(1, 2)?;
    rig.lot("a.aa", 1, PageLot::Refused)?;
    assert_eq!(rig.read()?, report(1, 1));
    let mut rows = PageRows::default();
    let read = page_read(row(&rig.kit, "a.aa")?.content, 2, PageEnd::Whole);
    let outcome = PageOutcome::Refused { reason: "is a logo".to_owned() };
    rows.keep(PageRecord { key: PageKey { part: 1, ..read.key }, outcome, ..read }, b"");
    add_layer(&rig.kit, &rows)?;
    rig.model = ContentHash::of(b"another reading model");
    rig.scanned("b.aa", 1)?;
    rig.kit.sync()?;
    assert_eq!(rig.read()?, report(1, 1));
    assert_eq!(rig.asked(), [pages_of("a.aa", 1..=2), pages_of("b.aa", [1]), pages_of("a.aa", [1])].concat());
    Ok(())
}

#[test]
fn two_drawers_draw_side_by_side() -> Tested {
    let rig = ReadingRig { side_by_side: 2, ..rig(2, 16)? };
    let drawer = Arc::clone(&rig.drawer);
    rig.drawer.at_page("a.aa", 1, Box::new(move || until(|| drawer.calls().len() == 2)));
    assert_eq!(rig.read()?, report(16, 0));
    assert_eq!((rig.drawer.opened(), rig.texts("a.aa")?), (2, texts_of("a.aa", 1..=16)));
    Ok(())
}

#[test]
fn a_plan_that_names_no_number_of_drawers_draws_with_one() -> Tested {
    let rig = ReadingRig { side_by_side: 0, ..rig(1, 2)? };
    assert_eq!((rig.read()?, rig.drawer.opened()), (report(2, 0), 1));
    Ok(())
}

#[test]
fn a_model_that_ends_once_reads_the_pages_it_held_again() -> Tested {
    let rig = rig(4, 9)?;
    rig.lot("a.aa", 3, PageLot::EndsOnce(whole("a.aa text 3")))?;
    assert_eq!(rig.read()?, report(9, 0));
    assert_eq!(rig.texts("a.aa")?, texts_of("a.aa", 1..=9));
    Ok(())
}

#[test]
fn a_page_that_ends_the_model_three_times_is_refused_once_a_blank_page_is_answered() -> Tested {
    let rig = rig(4, 9)?;
    rig.lot("a.aa", 3, PageLot::Ends)?;
    assert_eq!(rig.read()?, report(8, 1));
    let texts = rig.texts("a.aa")?;
    let refused = texts.iter().find(|text| text.starts_with("3 refused")).ok_or("page 3 is refused")?;
    assert!(refused.starts_with(&format!("3 refused: ended the reading model 3 times: {ENDED}")), "{refused}");
    let others = texts.iter().filter(|text| *text != refused).cloned().collect::<Vec<String>>();
    assert_eq!(others, texts_of("a.aa", (1..=9).filter(|number| *number != 3)));
    assert_eq!(rig.asked().iter().filter(|page| **page == "a.aa page 3").count(), 3);
    Ok(())
}

#[test]
fn a_model_that_ends_on_a_blank_page_too_stops_the_reading_and_blames_no_page() -> Tested {
    let rig = rig(1, 3)?;
    rig.lot("a.aa", 2, PageLot::Ends)?;
    rig.line.fake().stranger(PageLot::Ends);
    let told = rig.read()?;
    let ended = told.ended.clone().unwrap_or_default();
    let said = "the reading model ends on a blank page too, so no page is blamed: the model worker ended";
    assert!(ended.starts_with(said), "{ended}");
    assert_eq!((told.refused, told.read.saturating_add(rig.waiting())), (0, 3));
    Ok(())
}

#[test]
fn a_refused_page_names_the_model_and_an_undrawn_one_names_none() -> Tested {
    let rig = rig(1, 2)?;
    rig.lot("a.aa", 1, PageLot::Refused)?;
    rig.drawer.page("a.aa", 2, DrawLot::Undrawn("is damaged".to_owned()));
    rig.read()?;
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    let entry = snapshot.catalog().get(io, "a.aa")?.ok_or("the scan")?;
    let records = snapshot.pages().records(io, entry.state.content().ok_or("its content")?)?;
    let models: Vec<ContentHash> = records.iter().map(|record| record.by.model).collect();
    assert_eq!(models, [sift_testkit::reader::reading_model(), ContentHash::default()]);
    assert!(records.iter().all(|record| matches!(record.outcome, PageOutcome::Refused { .. })));
    Ok(())
}

#[test]
fn a_model_that_cannot_be_reached_ends_the_reading_with_that_reason() -> Tested {
    let rig = rig(1, 2)?;
    rig.line.outliner.turn_away(unreached(), usize::MAX, |_| true);
    assert_eq!(rig.read()?, PagesReport { ended: Some(UNREACHED.to_owned()), ..PagesReport::default() });
    assert_eq!((rig.line.outliner.looked(), rig.waiting()), (vec![PAGE_SIDE], 2));
    Ok(())
}

#[test]
fn a_model_that_cannot_be_reached_for_the_blank_page_blames_no_page() -> Tested {
    let rig = rig(1, 1)?;
    rig.lot("a.aa", 1, PageLot::Ends)?;
    rig.line.outliner.turn_away(unreached(), usize::MAX, |page| page.width() == CONTROL_SIDE);
    assert_eq!(rig.read()?, PagesReport { ended: Some(UNREACHED.to_owned()), ..PagesReport::default() });
    let looked = vec![PAGE_SIDE, PAGE_SIDE, PAGE_SIDE, CONTROL_SIDE];
    assert_eq!((rig.line.outliner.looked(), rig.waiting()), (looked, 1));
    Ok(())
}

fn unreached() -> WorkerFault {
    WorkerFault::Unreachable(UNREACHED.to_owned())
}

#[test]
fn pages_turned_away_for_want_of_room_are_looked_at_again_without_a_try() -> Tested {
    let rig = rig(1, 1)?;
    rig.line.outliner.turn_away(WorkerFault::Crowded, CROWDED_LOOKS, |_| true);
    assert_eq!(rig.read()?, report(1, 0));
    assert_eq!(rig.line.outliner.looked(), [PAGE_SIDE; CROWDED_LOOKS + 1]);
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", [1]), 0));
    Ok(())
}

#[test]
fn a_blank_page_turned_away_for_want_of_room_proves_nothing_and_blames_no_page() -> Tested {
    let rig = rig(1, 1)?;
    rig.lot("a.aa", 1, PageLot::Ends)?;
    rig.line.outliner.turn_away(WorkerFault::Crowded, usize::MAX, |page| page.width() == CONTROL_SIDE);
    let told = rig.read()?;
    let ended = told.ended.clone().unwrap_or_default();
    assert!(ended.starts_with("the reading model ended on every page it had to write for"), "{ended}");
    assert_eq!((told.read, told.refused, rig.waiting()), (0, 0, 1));
    assert_eq!(rig.line.outliner.looked(), [PAGE_SIDE, PAGE_SIDE, PAGE_SIDE, CONTROL_SIDE]);
    Ok(())
}

#[test]
fn a_recall_while_the_last_pages_are_waited_for_drops_them_and_ends_with_what_ended_the_reading() -> Tested {
    let rig = rig(2, 3)?;
    rig.lot("a.aa", 2, PageLot::Held(whole("a.aa text 2")))?;
    let third = pictured("a.aa", 3).map_err(|_damaged| "a picture of a page")?;
    rig.line.outliner.turn_away(unreached(), usize::MAX, move |page| page.pixels() == third.pixels());
    let told = std::thread::scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| rig.waiting() == 2 || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    assert_eq!(told, PagesReport { read: 1, ended: Some(UNREACHED.to_owned()), ..PagesReport::default() });
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", [1]), 2));
    Ok(())
}

#[test]
fn a_page_in_flight_when_the_reading_ends_is_waited_for_and_kept() -> Tested {
    let rig = rig(2, 3)?;
    rig.lot("a.aa", 2, PageLot::Held(whole("a.aa text 2")))?;
    let third = pictured("a.aa", 3).map_err(|_damaged| "a picture of a page")?;
    rig.line.outliner.turn_away(unreached(), usize::MAX, move |page| page.pixels() == third.pixels());
    let told = std::thread::scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| rig.waiting() == 2 || reading.is_finished());
        rig.line.let_go("a.aa", 2);
        ended(reading)
    })?;
    assert_eq!(told, PagesReport { read: 2, ended: Some(UNREACHED.to_owned()), ..PagesReport::default() });
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", [1, 2]), 1));
    Ok(())
}
