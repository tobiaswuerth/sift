use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{ScopedJoinHandle, scope};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_sched::pool::Pool;
use sift_sync::{HeldBack, PagesAtWork, ReadingTold};
use sift_testkit::clock::{Occurrence, Still, until};
use sift_testkit::drawer::DrawLot;
use sift_testkit::kit::nameless;
use sift_testkit::reader::{PageLot, STRANGER, whole};

use crate::nested::Tested;
use crate::reading_rig::{
    Read, ReadingRig, all, asked, back, begun, ended, held, listed, pages_of, reading_rig, restarted, stored, sum,
    texts, texts_of, until_all_arrived,
};

const WHY: &str = "a sync was asked for";
const LARGE_KEPT: usize = 5;
const LOOKS: usize = 2;
const MOST_LOOKS: usize = 8;
const A_WHOLE_PASS: usize = 2;
const MOST_TURNS: usize = 100;

fn rig_at(places: usize, clock: Arc<dyn Clock>, pages: u32, holding: &[u32]) -> Tested<ReadingRig> {
    let rig = ReadingRig::timed(places, clock)?;
    rig.scanned("a.aa", pages)?;
    rig.holding("a.aa", holding)?;
    Ok(rig)
}

fn rig(places: usize, pages: u32, holding: &[u32]) -> Tested<ReadingRig> {
    rig_at(places, Arc::new(Still::default()), pages, holding)
}

fn recalled(held: HeldBack) -> ReadingTold {
    ReadingTold { held, ended: Some(crate::reading_rig::recalled()), ..ReadingTold::default() }
}

fn until_recalled(rig: &ReadingRig) -> Occurrence {
    let line = Arc::clone(&rig.line);
    Box::new(move || until(|| line.recall().heeded()))
}

fn stored_of(rig: &ReadingRig, pages: u32) -> usize {
    stored(rig, "a.aa", 1..=pages).map_or(0, |read| read.len())
}

fn look_on(rig: &ReadingRig, still: &Still, reading: &ScopedJoinHandle<'_, Read>) {
    for _ in 0..LOOKS {
        let heard = locked(&rig.heard).len();
        still.advance(Duration::from_secs(1));
        until(|| locked(&rig.heard).len() > heard || reading.is_finished());
    }
}

#[test]
fn a_recall_keeps_what_was_read_and_does_not_wait_for_the_pages_at_the_model() -> Tested {
    let rig = rig(2, 9, &[2, 3])?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored_of(&rig, 9) == 1 || reading.is_finished());
        assert_eq!(rig.line.fake().asked(3).len(), 3);
        rig.line.recall().begin(WHY);
        ended(reading)
    })?;
    assert_eq!((told.reading, asked(&rig)), (recalled(back(1, 8)), pages_of("a.aa", 1..=3)));
    assert_eq!((held(&rig)?, stored_of(&rig, 9)), (vec!["a.aa".to_owned()], 1));
    rig.line.recall().end();
    rig.line.end();
    rig.readable("a.aa", 9)?;
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(9), texts_of("a.aa", 1..=9)));
    Ok(())
}

#[test]
fn a_recall_whose_model_is_ended_blames_no_page() -> Tested {
    let rig = rig(2, 9, &[2, 3])?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored_of(&rig, 9) == 1 && asked(&rig).len() == 3 || reading.is_finished());
        rig.line.recall().begin(WHY);
        rig.line.end();
        ended(reading)
    })?;
    assert_eq!(told.reading, recalled(back(1, 8)));
    Ok(())
}

#[test]
fn a_model_without_room_is_given_no_page_until_it_has_room() -> Tested {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let rig = rig_at(1, clock, 2, &[])?;
    rig.line.outliner.seam().crowd();
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| {
            still.advance(Duration::from_secs(1));
            locked(&rig.heard).len() > 1 || reading.is_finished()
        });
        assert_eq!((asked(&rig), listed(&rig).documents), (Vec::new(), 1));
        rig.line.outliner.seam().relieve();
        ended(reading)
    })?;
    assert_eq!((told.reading.entered, asked(&rig)), (all(2), pages_of("a.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_recall_while_a_blank_page_is_looked_at_blames_no_page() -> Tested {
    let rig = rig(1, 1, &[])?;
    rig.lot("a.aa", 1, PageLot::Ends)?;
    rig.line.fake().stranger(PageLot::Held(whole("")));
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(4).last().map(String::as_str), Some(STRANGER));
        until(|| listed(&rig).documents == 1 || reading.is_finished());
        rig.line.recall().begin(WHY);
        ended(reading)
    })?;
    assert_eq!(told.reading, recalled(back(1, 1)));
    Ok(())
}

#[test]
fn a_recall_while_a_scan_is_drawn_leaves_it_for_the_next_sync() -> Tested {
    let rig = rig(1, 9, &[1])?;
    rig.drawer.at_page("a.aa", 4, until_recalled(&rig));
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| rig.drawer.given() >= 3 || reading.is_finished());
        rig.line.recall().begin(WHY);
        ended(reading)
    })?;
    assert_eq!((told.reading, told.failures), (recalled(back(1, 9)), 0));
    assert_eq!((held(&rig)?, rig.kit.found("cover")?), (vec!["a.aa".to_owned()], Vec::<String>::new()));
    rig.line.recall().end();
    rig.line.end();
    rig.readable("a.aa", 9)?;
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(9), texts_of("a.aa", 1..=9)));
    Ok(())
}

#[test]
fn a_recall_before_the_first_page_reads_none_and_the_other_files_are_found() -> Tested {
    let rig = rig(1, 2, &[])?;
    rig.kit.tree.put("plain.md", "a note about the ferry");
    rig.line.recall().begin(WHY);
    assert_eq!((rig.read()?.reading, asked(&rig)), (recalled(back(1, 2)), Vec::new()));
    assert_eq!(rig.kit.found("ferry")?.len(), 1);
    Ok(())
}

#[test]
fn a_store_that_cannot_be_written_ends_the_sync_with_that_and_the_next_one_goes_on() -> Tested {
    let rig = rig(1, 3, &[2])?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored_of(&rig, 3) == 1 && rig.line.fake().asked(2).len() == 2 || reading.is_finished());
        let faults = &rig.kit.files.faults;
        faults.refuse_at(faults.changes());
        rig.line.let_go("a.aa", 2);
        ended(reading)
    });
    assert_eq!(told.err().map(|failure| failure.contains("store")), Some(true));
    let rig = restarted(rig)?;
    rig.line.end();
    rig.readable("a.aa", 3)?;
    let before = asked(&rig);
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(3), texts_of("a.aa", 1..=3)));
    let page = pages_of("a.aa", [1]).concat();
    assert_eq!(asked(&rig).iter().skip(before.len()).filter(|asked| **asked == page).count(), 0);
    Ok(())
}

#[test]
fn a_hearer_is_told_once_a_second_how_many_pages_are_finished_and_how_many_are_left() -> Tested {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let rig = rig_at(2, clock, 3, &[2, 3])?;
    let expected = PagesAtWork { finished: 1, held: back(1, 2) };
    let seconds = Cell::new(0);
    scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored_of(&rig, 3) == 1 && asked(&rig).len() == 3 || reading.is_finished());
        assert_eq!(locked(&rig.heard).clone(), Vec::new());
        until(|| {
            let heard = locked(&rig.heard).clone();
            if heard.len() == seconds.get() {
                seconds.set(seconds.get() + 1);
                still.advance(Duration::from_secs(1));
            }
            heard.contains(&expected) || heard.len() > seconds.get() || reading.is_finished()
        });
        rig.line.let_go("a.aa", 2);
        rig.line.let_go("a.aa", 3);
        ended(reading)
    })?;
    let heard = locked(&rig.heard).clone();
    assert_eq!((heard.contains(&expected), heard.len()), (true, seconds.get()), "{heard:?}");
    Ok(())
}

#[test]
fn every_page_is_drawn_and_its_scan_held_though_the_room_for_pictures_is_full() -> Tested {
    let rig = rig(1, 8, &[])?;
    for number in 2..=8 {
        rig.drawer.page("a.aa", number, DrawLot::Large);
    }
    rig.line.outliner.seam().crowd();
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(1, 8) && rig.drawer.given() == 8 || reading.is_finished());
        rig.line.outliner.seam().relieve();
        ended(reading)
    })?;
    assert_eq!((told.reading.entered.read, told.reading.entered.refused), (1, 7));
    let drawn: Vec<usize> = rig.drawer.calls().iter().map(|call| call.pages.len()).collect();
    let again: usize = drawn.iter().skip(1).sum();
    assert_eq!((drawn.first(), again), (Some(&8), 7 - LARGE_KEPT), "those that had no room are drawn once more");
    Ok(())
}

#[test]
fn every_scan_is_held_though_the_model_is_stuck_and_the_room_for_pictures_is_full() -> Tested {
    let mut rig = rig(1, 12, &[1])?;
    rig.kit.pool = Pool::start(1, Arc::clone(&rig.kit.clock))?;
    rig.scanned("b.aa", 13)?;
    for name in ["a.aa", "b.aa"] {
        rig.drawer.at_page(name, 1, until_all_arrived(&rig));
    }
    for (name, pages) in [("a.aa", 2..=12), ("b.aa", 1..=13)] {
        for number in pages {
            rig.drawer.page(name, number, DrawLot::Large);
        }
    }
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(2, 25) && !asked(&rig).is_empty() || reading.is_finished());
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!((told.reading.entered.read, told.reading.entered.refused), (1, 24));
    Ok(())
}

#[test]
fn a_sync_that_waits_for_the_model_alone_rests_and_ends_at_once_when_it_answers() -> Tested {
    let still = Arc::new(Still::default());
    let rig = rig_at(1, Arc::<Still>::clone(&still), 1, &[1])?;
    let rig = ReadingRig { every: Duration::from_mins(1), ..rig };
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| asked(&rig).len() == 1 && !locked(&rig.words).is_empty() || reading.is_finished());
        look_on(&rig, &still, &reading);
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    let looks = rig.looks.load(Ordering::SeqCst);
    assert!(looks < MOST_LOOKS, "the sync looked {looks} times");
    let turns = rig.line.recall().looks();
    assert!(turns < MOST_TURNS, "the reading took {turns} turns over one page");
    assert_eq!((told.reading.entered, held(&rig)?), (all(1), Vec::new()));
    Ok(())
}

#[test]
fn what_was_read_is_published_once_and_nothing_is_published_while_nothing_new_was_read() -> Tested {
    let still = Arc::new(Still::default());
    let rig = rig_at(1, Arc::<Still>::clone(&still), 2, &[2])?;
    let (numbers, told) = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored_of(&rig, 2) == 1 && asked(&rig).len() == 2 || reading.is_finished());
        let numbers = [(); 2].map(|()| {
            let passed = rig.looks.load(Ordering::SeqCst).saturating_add(A_WHOLE_PASS);
            until(|| rig.looks.load(Ordering::SeqCst) >= passed || reading.is_finished());
            look_on(&rig, &still, &reading);
            rig.kit.collection.snapshot().manifest().number
        });
        rig.line.let_go("a.aa", 2);
        (numbers, ended(reading))
    });
    assert_eq!(numbers[0], numbers[1]);
    assert_eq!(told?.reading.entered, all(2));
    Ok(())
}

#[test]
fn a_reading_that_gets_no_thread_leaves_the_scan_held_and_says_so_and_the_other_files_are_found() -> Tested {
    let mut rig = reading_rig(1)?;
    let converter = rig.kit.converter.take();
    rig.kit = nameless()?;
    rig.kit.converter = converter;
    rig.scanned("a.aa", 2)?;
    rig.kit.tree.put("plain.md", "a note about the ferry");
    let report = rig.read()?;
    let why = "its pages cannot be read: the work broke off: no thread could be started for it: a thread name cannot hold a null byte";
    assert_eq!((report.reading.ended, report.reading.held), (Some(crate::reading_rig::failed(why)), back(1, 2)));
    assert_eq!((held(&rig)?, rig.kit.found("ferry")?.len()), (vec!["a.aa".to_owned()], 1));
    Ok(())
}
