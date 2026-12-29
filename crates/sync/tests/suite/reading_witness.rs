use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::scope;
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{ModelSeam, WorkerFault};
use sift_proto::page::Picture;
use sift_sync::{PagesEntered, ReadingTold};
use sift_testkit::clock::{Still, until};
use sift_testkit::reader::{PageLot, READER_GONE, page_name, pictured, whole};

use crate::nested::Tested;
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, ended, held, listed, pages_of, reading_rig, refusals, stored, sum, texts,
    texts_of,
};

const MOST_LOOKS: usize = 5_000;
const TELLS: usize = 6;
const UNPROVEN: &str = "the reading model ended on every page it had to write for, so no page is blamed and all wait: ";
const MANY_TURNS: usize = 50;
const GONE: &str = "the agent at host.example:7000 cannot be reached";
const WITHOUT_WORDS: &str = "the reading model no longer writes the text of a page it had read, so no page is blamed: ";

fn rig(places: usize, pages: u32, ending: &[u32]) -> Tested<ReadingRig> {
    let rig = reading_rig(places)?;
    rig.scanned("a.aa", pages)?;
    ending.iter().try_for_each(|number| rig.lot("a.aa", *number, PageLot::Ends))?;
    Ok(rig)
}

fn said(told: &ReadingTold) -> &str {
    crate::reading_rig::why_it_failed(told)
}

#[test]
fn a_model_that_answers_a_blank_page_and_ends_on_all_others_is_left_after_eight_and_none_is_refused() -> Tested {
    let every: Vec<u32> = (1..=12).collect();
    let rig = rig(1, 12, &every)?;
    let told = rig.read()?.reading;
    assert!(said(&told).starts_with(UNPROVEN), "{told:?}");
    assert_eq!((told.entered, told.held), (all(0), back(1, 12)));
    let alone = |number: u32| asked(&rig).iter().filter(|page| **page == format!("a.aa page {number}")).count();
    assert_eq!(every.iter().filter(|number| alone(**number) == 3).count(), 8);
    rig.readable("a.aa", 12)?;
    assert_eq!(rig.read()?.reading.entered, all(12));
    Ok(())
}

#[test]
fn a_page_that_ends_the_model_waits_alone_and_is_refused_once_another_page_was_read() -> Tested {
    let rig = rig(2, 1, &[1])?;
    let told = rig.read()?.reading;
    assert!(said(&told).starts_with(UNPROVEN), "{told:?}");
    assert_eq!((told.entered, held(&rig)?), (all(0), vec!["a.aa".to_owned()]));
    rig.scanned("b.aa", 1)?;
    assert_eq!(rig.read()?.reading.entered, PagesEntered { read: 1, cut: 0, refused: 1 });
    let refused = refusals(&rig, "a.aa")?.concat();
    assert!(refused.starts_with("1: ended the reading model 3 times"), "{refused}");
    Ok(())
}

#[test]
fn a_page_read_without_a_letter_shows_nothing_of_a_model_and_one_with_a_letter_does() -> Tested {
    for (text, refused) in [("![]()", 0), ("", 0), ("![a quay]()", 1)] {
        let rig = rig(1, 2, &[2])?;
        rig.lot("a.aa", 1, PageLot::Read(whole(text)))?;
        let told = rig.read()?.reading;
        assert_eq!((told.entered.refused, told.held.documents), (refused, 1 - refused), "{text}");
    }
    Ok(())
}

fn worn(then: PageLot) -> Tested<ReadingTold> {
    worn_on(&rig(1, 3, &[])?, then)
}

fn worn_on(rig: &ReadingRig, then: PageLot) -> Tested<ReadingTold> {
    worn_with(rig, then, Vec::new())
}

fn worn_with(rig: &ReadingRig, then: PageLot, faults: Vec<WorkerFault>) -> Tested<ReadingTold> {
    let witness = pictured("a.aa", 1).map_err(|_damaged| "a picture of a page")?;
    rig.holding("a.aa", &[1, 2])?;
    let told = scope(|scope| {
        let reading = begun(scope, rig);
        assert_eq!(rig.line.fake().asked(1), pages_of("a.aa", [1]));
        rig.line.let_go("a.aa", 1);
        assert_eq!(rig.line.fake().asked(2), pages_of("a.aa", [1, 2]));
        until(|| stored(rig, "a.aa", [1]).is_ok_and(|read| read.len() == 1) || reading.is_finished());
        let lots = [(1, then), (2, PageLot::Ends), (3, PageLot::Ends)];
        let lay = || {
            locked(&rig.line.decoder.turned_at).insert(witness.pixels().to_vec(), faults);
            lots.into_iter().try_for_each(|(number, lot)| rig.lot("a.aa", number, lot))
        };
        rig.line.end_after(|| lay().map_err(|failure| failure.to_string()))?;
        ended(reading)
    })?;
    assert_eq!((listed(rig), stored(rig, "a.aa", 1..=3)?.len()), (sum(1, 3), 1));
    Ok(told.reading)
}

#[test]
fn a_part_of_a_witness_that_is_turned_away_is_asked_again_one_refused_shows_no_words_and_one_lost_ends_it() -> Tested {
    let refused = WorkerFault::Refused("the picture is too dark".to_owned());
    let lost = WorkerFault::Unreachable(GONE.to_owned());
    let (words, blank) = (PageLot::Read(whole("a.aa text 1")), PageLot::Read(whole("![]()")));
    for (faults, then, why) in [
        (vec![WorkerFault::Crowded; 2], blank, WITHOUT_WORDS),
        (vec![refused], words.clone(), WITHOUT_WORDS),
        (vec![lost], words, GONE),
    ] {
        let rig = rig(1, 3, &[])?;
        let told = worn_with(&rig, then, faults)?;
        assert!(said(&told).starts_with(why), "{told:?}");
        let unasked: usize = locked(&rig.line.decoder.turned_at).values().map(Vec::len).sum();
        assert_eq!((told.entered, unasked), (all(0), 0));
    }
    Ok(())
}

#[test]
fn a_model_that_can_write_no_more_is_told_by_a_page_it_had_read_and_no_page_is_refused() -> Tested {
    for then in [PageLot::Refused, PageLot::Read(whole("![]()"))] {
        let told = worn(then)?;
        assert!(said(&told).starts_with(WITHOUT_WORDS), "{told:?}");
        assert_eq!(told.entered, all(0));
    }
    Ok(())
}

#[test]
fn a_model_that_ends_on_a_page_it_had_read_ends_the_reading_with_its_reason() -> Tested {
    let told = worn(PageLot::Ends)?;
    assert_eq!((said(&told), told.entered), (READER_GONE, all(0)));
    Ok(())
}

fn worn_with_the_witness_turned_away(fault: WorkerFault, times: usize) -> Tested<ReadingTold> {
    let rig = rig(1, 3, &[])?;
    let first = pictured("a.aa", 1).map_err(|_damaged| "a picture of a page")?;
    let looks = AtomicUsize::new(0);
    let again = move |page: &Picture| page.pixels() == first.pixels() && looks.fetch_add(1, Ordering::SeqCst) > 0;
    rig.line.outliner.turn_away(fault, times, again);
    worn_on(&rig, PageLot::Ends)
}

#[test]
fn a_witness_that_cannot_be_reached_ends_the_reading_with_that_reason() -> Tested {
    let told = worn_with_the_witness_turned_away(WorkerFault::Unreachable(GONE.to_owned()), usize::MAX)?;
    assert_eq!((said(&told), told.entered), (GONE, all(0)));
    Ok(())
}

#[test]
fn a_witness_turned_away_for_want_of_room_is_asked_again_and_blames_no_page_till_it_answers() -> Tested {
    let told = worn_with_the_witness_turned_away(WorkerFault::Crowded, 5)?;
    assert_eq!((said(&told), told.entered), (READER_GONE, all(0)));
    Ok(())
}

#[test]
fn a_witness_is_not_looked_at_while_the_model_has_no_room_and_once_when_it_has() -> Tested {
    let rig = rig(1, 2, &[])?;
    let shown = |number| pictured("a.aa", number).map_err(|_damaged| "a picture of a page");
    let (witness, doubted) = (shown(1)?, shown(2)?);
    let (looks, collected) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
    let (looked, shut, early) = (Arc::clone(&looks), Arc::clone(&collected), doubted.clone());
    let outliner = &rig.line.outliner;
    outliner.turn_away(WorkerFault::Crowded, usize::MAX, move |page| {
        looked.fetch_add(usize::from(page.pixels() == witness.pixels()), Ordering::SeqCst);
        page.pixels() == early.pixels() && !shut.load(Ordering::SeqCst)
    });
    let (seen, losses) = (Arc::clone(outliner), AtomicUsize::new(0));
    outliner.turn_away(WorkerFault::Ended(GONE.to_owned()), 3, move |page| {
        let lost = page.pixels() == doubted.pixels();
        if lost && losses.fetch_add(1, Ordering::SeqCst) == 2 {
            seen.seam().crowd();
        }
        lost
    });
    let while_full = AtomicUsize::new(0);
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored(&rig, "a.aa", [1]).is_ok_and(|read| read.len() == 1) || reading.is_finished());
        collected.store(true, Ordering::SeqCst);
        until(|| !outliner.standing().roomy);
        let stood = outliner.stood();
        until(|| outliner.stood() > stood + MANY_TURNS || reading.is_finished());
        while_full.store(looks.load(Ordering::SeqCst), Ordering::SeqCst);
        outliner.seam().relieve();
        ended(reading)
    })?;
    assert_eq!((while_full.into_inner(), looks.load(Ordering::SeqCst)), (1, 2));
    assert_eq!((told.reading.entered, told.reading.ended), (PagesEntered { read: 1, cut: 0, refused: 1 }, None));
    Ok(())
}

#[test]
fn no_page_is_begun_beside_one_that_is_asked_alone_so_that_none_is_blamed_for_another() -> Tested {
    let still = Arc::new(Still::default());
    let rig = ReadingRig::timed(4, Arc::<Still>::clone(&still))?;
    rig.scanned("a.aa", 9)?;
    rig.holding("a.aa", &[1])?;
    let first = pictured("a.aa", 1).map_err(|_damaged| "a picture of a page")?;
    let ends = || WorkerFault::Ended(READER_GONE.to_owned());
    locked(&rig.line.decoder.turned_at).insert(first.pixels().to_vec(), vec![ends(), ends()]);
    let alone = || rig.line.fake().asked(0).iter().filter(|page| **page == "a.aa page 1").count();
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| locked(&rig.line.decoder.turned_at).values().all(Vec::is_empty) || reading.is_finished());
        let at_first = asked(&rig).len();
        for _ in 0..TELLS {
            let told = locked(&rig.heard).len();
            still.advance(Duration::from_secs(1));
            until(|| locked(&rig.heard).len() > told || reading.is_finished());
        }
        assert_eq!((alone(), asked(&rig).len()), (1, at_first));
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!((told.reading.entered, texts(&rig, "a.aa")?), (all(9), texts_of("a.aa", 1..=9)));
    Ok(())
}

#[test]
fn a_page_that_ended_the_model_three_times_waits_for_the_scans_that_are_still_drawn() -> Tested {
    let rig = ReadingRig { side_by_side: 2, ..rig(1, 1, &[1])? };
    rig.scanned("b.aa", 1)?;
    let line = Arc::downgrade(&rig.line);
    let looked = move || line.upgrade().is_none_or(|line| line.outliner.looked().len() > 3);
    rig.drawer.at_page("b.aa", 1, Box::new(move || until(&looked)));
    let told = rig.read()?.reading;
    assert_eq!((told.ended, told.entered), (None, PagesEntered { read: 1, cut: 0, refused: 1 }));
    Ok(())
}

#[test]
fn a_page_that_is_to_be_asked_alone_waits_while_another_page_is_at_the_model() -> Tested {
    let rig = ReadingRig { most_looks: MOST_LOOKS, ..rig(4, 2, &[])? };
    rig.holding("a.aa", &[1])?;
    let second = pictured("a.aa", 2).map_err(|_damaged| "a picture of a page")?;
    let (turned, reached) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let seen = Arc::clone(&turned);
    let is_second = move |page: &Picture| {
        let second_asked = page.pixels() == second.pixels();
        seen.fetch_add(usize::from(second_asked), Ordering::SeqCst);
        second_asked
    };
    rig.line.outliner.turn_away(WorkerFault::Ended(READER_GONE.to_owned()), 2, is_second);
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| turned.load(Ordering::SeqCst) >= 2 || reading.is_finished());
        reached.store(asked(&rig).iter().filter(|page| **page == page_name("a.aa", 2)).count(), Ordering::SeqCst);
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!(reached.load(Ordering::SeqCst), 0, "the page was asked again while the other was still at the model");
    assert_eq!(told.reading.entered, all(2));
    Ok(())
}

#[test]
fn a_page_that_is_answered_after_two_losses_keeps_no_other_page_waiting() -> Tested {
    let rig = ReadingRig { most_looks: MOST_LOOKS, ..rig(4, 9, &[])? };
    rig.holding("a.aa", &[1])?;
    let first = pictured("a.aa", 1).map_err(|_damaged| "a picture of a page")?;
    let gone = WorkerFault::Ended(READER_GONE.to_owned());
    rig.line.outliner.turn_away(gone, 2, move |page| page.pixels() == first.pixels());
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| (2..=9).all(|page| asked(&rig).contains(&page_name("a.aa", page))) || reading.is_finished());
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!(told.reading.entered, all(9));
    Ok(())
}
