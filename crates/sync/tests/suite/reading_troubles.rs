use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_convert::ConvertFault;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_encode::WorkerFault;
use sift_store::records::PageRecord;
use sift_sync::{PagesEntered, ReadingTold};
use sift_testkit::clock::until;
use sift_testkit::converter::{Readout, lay};
use sift_testkit::drawer::{DrawLot, late, reopen};
use sift_testkit::reader::{PageLot, reading_model, whole};

use crate::nested::Tested;
use crate::paged::scan;
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, ended, failed, held, pages_of, reading_rig, records, refusals, texts,
    texts_of, why_it_failed,
};

const DRAW_LATE: &str = "the convert worker did not answer within 5 s: it is ended";
const HEAP: &str = "the convert worker ended: no memory is left";
const ENDED: &str = "the model worker ended";
const UNREACHED: &str = "the agent at host.example:7000 cannot be reached";
const PAGE_SIDE: u32 = 4;
const CONTROL_SIDE: u32 = 64;
const CROWDED_LOOKS: usize = 5;

const fn taken(read: u64, refused: u64) -> PagesEntered {
    PagesEntered { read, cut: 0, refused }
}

fn rig(places: usize, pages: u32) -> Tested<ReadingRig> {
    let rig = reading_rig(places)?;
    rig.scanned("a.aa", pages)?;
    Ok(rig)
}

fn heap() -> ConvertFault {
    ConvertFault::Ended(HEAP.to_owned())
}

fn unreached() -> WorkerFault {
    WorkerFault::Unreachable(UNREACHED.to_owned())
}

fn ended_with(pages: u64, reason: &str) -> ReadingTold {
    ReadingTold { held: back(1, pages), ended: Some(failed(reason)), ..ReadingTold::default() }
}

#[test]
fn a_page_that_cannot_be_drawn_is_refused_with_its_reason_and_the_others_are_read() -> Tested {
    let rig = rig(2, 3)?;
    rig.drawer.page("a.aa", 1, DrawLot::Undrawn("is damaged".to_owned()));
    rig.drawer.page("a.aa", 3, DrawLot::Misshapen);
    assert_eq!(rig.read()?.reading, ReadingTold { entered: taken(1, 2), ..ReadingTold::default() });
    assert_eq!(texts(&rig, "a.aa")?, texts_of("a.aa", [2]));
    assert_eq!(refusals(&rig, "a.aa")?, ["1: is damaged", "3: was drawn as something that is no picture"]);
    assert_eq!((rig.drawer.opened(), held(&rig)?), (1, Vec::new()));
    Ok(())
}

#[test]
fn seven_quick_pages_and_one_that_never_comes_give_seven_and_cost_that_page_alone() -> Tested {
    let rig = rig(8, 8)?;
    rig.drawer.page("a.aa", 4, DrawLot::Stops(late()));
    assert_eq!(rig.read()?.reading.entered, taken(7, 1));
    assert_eq!(refusals(&rig, "a.aa")?, [format!("4: {DRAW_LATE}")]);
    assert_eq!(texts(&rig, "a.aa")?, texts_of("a.aa", (1..=8).filter(|number| *number != 4)));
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
    assert_eq!(rig.read()?.reading.entered, all(10));
    assert_eq!((texts(&rig, "a.aa")?, rig.drawer.opened()), (texts_of("a.aa", 1..=10), 4));
    Ok(())
}

#[test]
fn a_file_that_the_drawer_refuses_as_a_whole_costs_one_call_a_window() -> Tested {
    let rig = rig(1, 10)?;
    rig.drawer.refuse_file("a.aa", ConvertFault::Refused("is protected by a password".to_owned()));
    assert_eq!(rig.read()?.reading.entered, taken(0, 10));
    let expected: Vec<String> = (1..=10).map(|number| format!("{number}: is protected by a password")).collect();
    assert_eq!((refusals(&rig, "a.aa")?, rig.kit.found("cover")?.len()), (expected, 1));
    assert_eq!((rig.drawer.calls().len(), rig.drawer.opened(), asked(&rig).len()), (2, 1, 0));
    Ok(())
}

#[test]
fn a_file_of_which_eight_pages_stop_the_drawer_is_left_at_that() -> Tested {
    let rig = rig(1, 40)?;
    for number in 2..=40 {
        rig.drawer.page("a.aa", number, DrawLot::Stops(heap()));
    }
    assert_eq!(rig.read()?.reading.entered, taken(1, 39));
    let others = format!("is left out, as 8 pages of its file before it stopped the convert worker: {HEAP}");
    let stopped = (2..=9).map(|number| format!("{number}: {HEAP}"));
    let left_out = (10..=40).map(|number| format!("{number}: {others}"));
    assert_eq!(refusals(&rig, "a.aa")?, stopped.chain(left_out).collect::<Vec<String>>());
    assert_eq!((texts(&rig, "a.aa")?, rig.drawer.opened()), (texts_of("a.aa", [1]), 17));
    Ok(())
}

#[test]
fn without_a_drawer_a_scan_is_left_for_a_later_sync_and_the_other_files_are_found() -> Tested {
    let rig = rig(1, 3)?;
    rig.kit.tree.put("plain.md", "a note about the ferry");
    rig.drawer.close(ConvertFault::Unreachable("sift-convert was not found".to_owned()));
    let report = rig.read()?;
    let why = "no page is drawn: sift-convert was not found";
    assert_eq!(report.reading, ended_with(3, why));
    assert_eq!((report.failures, report.added, rig.kit.found("ferry")?.len()), (0, 1, 1));
    assert_eq!((held(&rig)?, asked(&rig)), (vec!["a.aa".to_owned()], Vec::new()));
    reopen(&rig.drawer);
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(3), texts_of("a.aa", 1..=3)));
    Ok(())
}

#[test]
fn a_page_the_model_refuses_is_refused_and_tried_again_by_another_model() -> Tested {
    let mut rig = rig(2, 3)?;
    rig.lot("a.aa", 2, PageLot::Refused)?;
    rig.drawer.page("a.aa", 3, DrawLot::Undrawn("is damaged".to_owned()));
    assert_eq!(rig.read()?.reading.entered, taken(1, 2));
    assert_eq!(refusals(&rig, "a.aa")?, ["2: the fake reader refuses this page", "3: is damaged"]);
    rig.lot("a.aa", 2, PageLot::Read(whole("a.aa text 2")))?;
    assert_eq!(rig.read()?.reading, ReadingTold::default(), "the same model is not asked again");
    rig.model = ContentHash::of(b"another reading model");
    let drawn = rig.drawer.calls().len();
    assert_eq!(rig.read()?.reading.entered, taken(2, 1));
    assert_eq!(
        (texts(&rig, "a.aa")?, refusals(&rig, "a.aa")?),
        (texts_of("a.aa", 1..=2), vec!["3: is damaged".into()])
    );
    assert_eq!(asked(&rig).last(), pages_of("a.aa", [2]).last());
    let again: Vec<Vec<u32>> = rig.drawer.calls().into_iter().skip(drawn).map(|call| call.pages).collect();
    assert_eq!(again, [[2]], "only the page the earlier model refused is drawn again");
    assert_eq!((rig.read()?.reading, rig.drawer.calls().len()), (ReadingTold::default(), drawn + 1));
    Ok(())
}

#[test]
fn two_drawers_draw_side_by_side() -> Tested {
    let rig = ReadingRig { side_by_side: 2, ..rig(2, 16)? };
    let drawer = Arc::clone(&rig.drawer);
    rig.drawer.at_page("a.aa", 1, Box::new(move || until(|| drawer.calls().len() == 2)));
    assert_eq!(rig.read()?.reading.entered, all(16));
    assert_eq!((rig.drawer.opened(), texts(&rig, "a.aa")?), (2, texts_of("a.aa", 1..=16)));
    Ok(())
}

#[test]
fn a_plan_that_names_no_number_of_drawers_draws_with_one() -> Tested {
    let rig = ReadingRig { side_by_side: 0, ..rig(1, 2)? };
    assert_eq!((rig.read()?.reading.entered, rig.drawer.opened()), (all(2), 1));
    Ok(())
}

#[test]
fn a_model_that_ends_once_reads_the_pages_it_held_again() -> Tested {
    let rig = rig(4, 9)?;
    rig.lot("a.aa", 3, PageLot::EndsOnce(whole("a.aa text 3")))?;
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(9), texts_of("a.aa", 1..=9)));
    Ok(())
}

#[test]
fn a_page_that_ends_the_model_three_times_is_refused_once_a_blank_page_is_answered() -> Tested {
    let rig = rig(4, 9)?;
    rig.lot("a.aa", 3, PageLot::Ends)?;
    assert_eq!(rig.read()?.reading.entered, taken(8, 1));
    let refused = refusals(&rig, "a.aa")?.concat();
    assert!(refused.starts_with(&format!("3: ended the reading model 3 times: {ENDED}")), "{refused}");
    assert_eq!(texts(&rig, "a.aa")?, texts_of("a.aa", (1..=9).filter(|number| *number != 3)));
    assert_eq!(asked(&rig).iter().filter(|page| **page == "a.aa page 3").count(), 3);
    Ok(())
}

#[test]
fn a_model_that_ends_on_a_blank_page_too_stops_the_reading_and_blames_no_page() -> Tested {
    let rig = rig(1, 2)?;
    rig.lot("a.aa", 2, PageLot::Ends)?;
    rig.line.fake().stranger(PageLot::Ends);
    let told = rig.read()?.reading;
    let said = "the reading model ends on a blank page too, so no page is blamed: the model worker ended";
    assert_eq!((why_it_failed(&told).starts_with(said), told.entered, told.held), (true, all(0), back(1, 1)));
    rig.readable("a.aa", 2)?;
    rig.line.end();
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(2), texts_of("a.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_refused_page_names_the_model_and_its_picture_and_an_undrawn_one_names_neither() -> Tested {
    let (sound, troubled) = (rig(4, 4)?, rig(4, 4)?);
    troubled.lot("a.aa", 1, PageLot::Refused)?;
    troubled.drawer.page("a.aa", 2, DrawLot::Undrawn("is damaged".to_owned()));
    troubled.lot("a.aa", 3, PageLot::Ends)?;
    assert_eq!((sound.read()?.reading.entered, troubled.read()?.reading.entered), (taken(4, 0), taken(1, 3)));
    let shown = |records: &[PageRecord]| -> Vec<Option<ContentHash>> {
        records.iter().map(|record| record.picture().copied()).collect()
    };
    let (mut expected, kept) = (shown(&records(&sound, "a.aa")?), records(&troubled, "a.aa")?);
    assert_eq!(expected.iter().flatten().count(), 4);
    *expected.get_mut(1).ok_or("the second page")? = None;
    let models: Vec<ContentHash> = kept.iter().map(|record| record.by.readers).collect();
    let own = reading_model();
    assert_eq!((shown(&kept), models), (expected, vec![own, ContentHash::default(), own, own]));
    Ok(())
}

#[test]
fn a_model_that_cannot_be_reached_ends_the_reading_with_that_reason_and_leaves_the_scan_held() -> Tested {
    let rig = rig(1, 2)?;
    rig.line.outliner.turn_away(unreached(), usize::MAX, |_| true);
    assert_eq!(rig.read()?.reading, ended_with(2, UNREACHED));
    assert_eq!((rig.line.outliner.looked(), held(&rig)?), (vec![PAGE_SIDE], vec!["a.aa".to_owned()]));
    Ok(())
}

#[test]
fn a_model_that_cannot_be_reached_for_the_blank_page_blames_no_page() -> Tested {
    let rig = rig(1, 1)?;
    rig.lot("a.aa", 1, PageLot::Ends)?;
    rig.line.outliner.turn_away(unreached(), usize::MAX, |page| page.width() == CONTROL_SIDE);
    assert_eq!(rig.read()?.reading, ended_with(1, UNREACHED));
    assert_eq!(rig.line.outliner.looked(), [PAGE_SIDE, PAGE_SIDE, PAGE_SIDE, CONTROL_SIDE]);
    Ok(())
}

#[test]
fn pages_turned_away_for_want_of_room_are_looked_at_again_without_a_try() -> Tested {
    let rig = rig(1, 1)?;
    rig.line.outliner.turn_away(WorkerFault::Crowded, CROWDED_LOOKS, |_| true);
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(1), texts_of("a.aa", [1])));
    assert_eq!(rig.line.outliner.looked(), [PAGE_SIDE; CROWDED_LOOKS + 1]);
    Ok(())
}

#[test]
fn a_blank_page_turned_away_for_want_of_room_waits_as_any_page_does_and_then_proves_what_it_can() -> Tested {
    let rig = rig(1, 1)?;
    rig.lot("a.aa", 1, PageLot::Ends)?;
    rig.line.outliner.turn_away(WorkerFault::Crowded, 2, |page| page.width() == CONTROL_SIDE);
    let told = rig.read()?.reading;
    let said = "the reading model ended on every page it had to write for";
    assert_eq!((why_it_failed(&told).starts_with(said), told.entered, told.held), (true, all(0), back(1, 1)));
    let controls = [CONTROL_SIDE; 3];
    assert_eq!(rig.line.outliner.looked(), [&[PAGE_SIDE; 3][..], &controls[..]].concat());
    Ok(())
}

#[test]
fn a_recall_after_the_model_went_out_of_reach_ends_with_what_ended_the_reading() -> Tested {
    let rig = rig(2, 3)?;
    rig.line.outliner.turn_away(unreached(), 1, |_| true);
    let line = Arc::clone(&rig.line);
    rig.drawer.at_page("a.aa", 3, Box::new(move || until(|| !line.outliner.looked().is_empty())));
    let told = std::thread::scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| !rig.line.outliner.looked().is_empty() || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    assert_eq!(told.reading, ended_with(3, UNREACHED));
    assert_eq!((held(&rig)?, rig.kit.found("cover")?.len()), (vec!["a.aa".to_owned()], 0));
    Ok(())
}

#[test]
fn a_part_of_a_page_that_the_model_refuses_is_left_out_and_the_page_is_read() -> Tested {
    let rig = rig(1, 2)?;
    locked(&rig.line.decoder.turned).push(WorkerFault::Refused("the crop is too dark".to_owned()));
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(2), texts_of("a.aa", [2])));
    assert_eq!((rig.read()?.reading, asked(&rig).len()), (ReadingTold::default(), 2));
    Ok(())
}

#[test]
fn a_model_that_goes_out_of_reach_between_the_outline_and_the_words_leaves_the_outline_stored() -> Tested {
    let rig = rig(1, 1)?;
    locked(&rig.line.decoder.turned).push(unreached());
    assert_eq!(rig.read()?.reading, ended_with(1, UNREACHED));
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(1), texts_of("a.aa", [1])));
    assert_eq!(asked(&rig), pages_of("a.aa", [1]), "the layout of the page is asked for once");
    Ok(())
}

#[test]
fn a_part_turned_away_for_want_of_room_is_asked_again_without_a_try() -> Tested {
    let rig = rig(1, 1)?;
    *locked(&rig.line.decoder.turned) = vec![WorkerFault::Crowded; CROWDED_LOOKS];
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(1), texts_of("a.aa", [1])));
    Ok(())
}

#[test]
fn a_part_that_is_refused_or_crowded_out_in_its_answer_is_treated_as_one_turned_away() -> Tested {
    let refused = WorkerFault::Refused("the picture is too dark".to_owned());
    for (fault, read, words) in [(refused, 2, vec![2]), (WorkerFault::Crowded, 2, vec![1, 2])] {
        let rig = rig(1, 2)?;
        locked(&rig.line.decoder.answered).push(fault.clone());
        assert_eq!(
            (rig.read()?.reading.entered, texts(&rig, "a.aa")?),
            (all(read), texts_of("a.aa", words)),
            "{fault}"
        );
        assert_eq!(asked(&rig).len(), 2, "each page is laid out once");
    }
    Ok(())
}

#[test]
fn a_page_for_which_the_model_answers_without_a_page_is_refused_with_that_reason() -> Tested {
    let rig = rig(1, 1)?;
    rig.line.outliner.pageless.store(true, Ordering::SeqCst);
    let entered = rig.read()?.reading.entered;
    assert_eq!((entered.read, entered.refused, refusals(&rig, "a.aa")?.len()), (0, 1, 1));
    Ok(())
}

#[test]
fn a_document_without_a_word_names_its_refused_page_though_another_was_read_and_held_none() -> Tested {
    let rig = reading_rig(2)?;
    lay(&rig.converter, "a.aa", vec![scan(Readout::of(Vec::new()), 2, &[1, 2])]);
    rig.kit.tree.put("a.aa", "the bytes of a.aa");
    rig.lot("a.aa", 1, PageLot::Read(whole("")))?;
    rig.lot("a.aa", 2, PageLot::Refused)?;
    assert_eq!(rig.read()?.reading.entered, PagesEntered { read: 1, cut: 0, refused: 1 });
    let why = rig.kit.read("kit/a.aa", 1 << 12).err().ok_or("a document without text")?.to_string();
    assert!(why.starts_with("`kit/a.aa` holds no text: its page could not be read: "), "{why}");
    Ok(())
}
