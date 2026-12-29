use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::scope;
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{ModelSeam, WorkerFault};
use sift_proto::page::Picture;
use sift_sync::PagesReport;
use sift_testkit::clock::{Still, until};
use sift_testkit::reader::{PageLot, READER_GONE, pictured, whole};

use crate::nested::Tested;
use crate::reading_ends::{begun, ended};
use crate::reading_rig::{ReadingRig, pages_of, reading_rig, texts_of};

const UNPROVEN: &str = "the reading model ended on every page it had to write for, so no page is blamed and all wait: ";
const MANY_TURNS: usize = 50;
const GONE: &str = "the agent at host.example:7000 cannot be reached";
const WITHOUT_WORDS: &str = "the reading model no longer writes the text of a page it had read, so no page is blamed: ";

fn rig(places: usize, pages: u32, ending: &[u32]) -> Tested<ReadingRig> {
    let rig = reading_rig(places)?;
    rig.scanned("a.aa", pages)?;
    ending.iter().try_for_each(|number| rig.lot("a.aa", *number, PageLot::Ends))?;
    rig.kit.sync()?;
    Ok(rig)
}

fn said(told: &PagesReport) -> &str {
    told.ended.as_deref().unwrap_or_default()
}

#[test]
fn a_model_that_answers_a_blank_page_and_ends_on_all_others_is_left_after_eight_and_none_is_refused() -> Tested {
    let every: Vec<u32> = (1..=12).collect();
    let rig = rig(1, 12, &every)?;
    let told = rig.read()?;
    assert!(said(&told).starts_with(UNPROVEN), "{told:?}");
    assert_eq!((told.read, told.refused, rig.waiting()), (0, 0, 12));
    let alone = |number: u32| rig.asked().iter().filter(|page| **page == format!("a.aa page {number}")).count();
    assert_eq!(every.iter().filter(|number| alone(**number) == 3).count(), 8);
    rig.readable("a.aa", 12)?;
    assert_eq!(rig.read()?, PagesReport { read: 12, ..PagesReport::default() });
    Ok(())
}

#[test]
fn a_page_that_ends_the_model_waits_alone_and_is_refused_once_another_page_was_read() -> Tested {
    let rig = rig(2, 1, &[1])?;
    let told = rig.read()?;
    assert!(said(&told).starts_with(UNPROVEN), "{told:?}");
    assert_eq!((told.read, told.refused, rig.waiting()), (0, 0, 1));
    rig.scanned("b.aa", 1)?;
    rig.kit.sync()?;
    assert_eq!(rig.read()?, PagesReport { read: 1, refused: 1, ..PagesReport::default() });
    assert!(rig.texts("a.aa")?.concat().starts_with("1 refused: ended the reading model 3 times"));
    Ok(())
}

#[test]
fn a_page_read_without_a_letter_shows_nothing_of_a_model_and_one_with_a_letter_does() -> Tested {
    for (text, refused) in [("![]()", 0), ("", 0), ("![a quay]()", 1)] {
        let rig = rig(1, 2, &[2])?;
        rig.lot("a.aa", 1, PageLot::Read(whole(text)))?;
        let told = rig.read()?;
        assert_eq!((told.read, told.refused, rig.waiting()), (1, refused, 1 - refused), "{text}");
    }
    Ok(())
}

fn worn(then: PageLot) -> Tested<PagesReport> {
    worn_on(&rig(1, 3, &[])?, then)
}

fn worn_on(rig: &ReadingRig, then: PageLot) -> Tested<PagesReport> {
    for number in [1, 2] {
        rig.lot("a.aa", number, PageLot::Held(whole(&format!("a.aa text {number}"))))?;
    }
    let told = scope(|scope| {
        let reading = begun(scope, rig);
        assert_eq!(rig.line.fake().asked(1), pages_of("a.aa", [1]));
        rig.line.let_go("a.aa", 1);
        assert_eq!(rig.line.fake().asked(2), pages_of("a.aa", [1, 2]));
        let lots = [(1, then), (2, PageLot::Ends), (3, PageLot::Ends)];
        let lay = || lots.into_iter().try_for_each(|(number, lot)| rig.lot("a.aa", number, lot));
        rig.line.end_after(|| lay().map_err(|failure| failure.to_string()))?;
        ended(reading)
    })?;
    assert_eq!((rig.waiting(), rig.texts("a.aa")?), (2, texts_of("a.aa", [1])));
    Ok(told)
}

#[test]
fn a_model_that_can_write_no_more_is_told_by_a_page_it_had_read_and_no_page_is_refused() -> Tested {
    for then in [PageLot::Refused, PageLot::Read(whole("![]()"))] {
        let told = worn(then)?;
        assert!(said(&told).starts_with(WITHOUT_WORDS), "{told:?}");
        assert_eq!((told.read, told.refused), (1, 0));
    }
    Ok(())
}

#[test]
fn a_model_that_ends_on_a_page_it_had_read_ends_the_reading_with_its_reason() -> Tested {
    let told = worn(PageLot::Ends)?;
    assert_eq!((said(&told), told.read, told.refused), (READER_GONE, 1, 0));
    Ok(())
}

fn worn_with_the_witness_turned_away(fault: WorkerFault, times: usize) -> Tested<PagesReport> {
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
    assert_eq!((said(&told), told.read, told.refused), (GONE, 1, 0));
    Ok(())
}

#[test]
fn a_witness_turned_away_for_want_of_room_is_asked_again_and_blames_no_page_till_it_answers() -> Tested {
    let told = worn_with_the_witness_turned_away(WorkerFault::Crowded, 5)?;
    assert_eq!((said(&told), told.read, told.refused), (READER_GONE, 1, 0));
    Ok(())
}

#[test]
fn a_witness_is_not_looked_at_while_the_model_has_no_room_and_once_when_it_has() -> Tested {
    let clock = Arc::new(Still::default());
    let rig = ReadingRig::timed(1, Arc::<Still>::clone(&clock))?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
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
        until(|| {
            clock.advance(Duration::from_secs(1));
            locked(&rig.heard).last().is_some_and(|heard| heard.read == 1)
        });
        collected.store(true, Ordering::SeqCst);
        until(|| !outliner.standing().roomy);
        let stood = outliner.stood();
        until(|| outliner.stood() > stood + MANY_TURNS || reading.is_finished());
        while_full.store(looks.load(Ordering::SeqCst), Ordering::SeqCst);
        outliner.seam().relieve();
        ended(reading)
    })?;
    assert_eq!((while_full.into_inner(), looks.load(Ordering::SeqCst)), (1, 2));
    assert_eq!((told.read, told.refused, told.ended), (1, 1, None));
    Ok(())
}
