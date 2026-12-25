use std::cell::Cell;
use std::sync::Arc;
use std::thread::{Scope, ScopedJoinHandle, scope};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_sync::{PagesHeard, PagesReport};
use sift_testkit::clock::{Occurrence, Still, until};
use sift_testkit::drawer::DrawLot;
use sift_testkit::kit::nameless;
use sift_testkit::reader::{PageLot, STRANGER, whole};
use sift_testkit::reader_line::Following;
use sift_testkit::seeded::Seeded;

use crate::nested::Tested;
use crate::paged::{assert_pages_add_up, row};
use crate::reading_rig::{ReadingRig, pages_of, reading_rig, texts_of};

const WHY: &str = "a sync was asked for";
const FOLDED: u64 = 4;
const LOOKS: usize = 12;
const LONG_TEXT: usize = 256 << 10;
const PUBLISHED_EVERY: Duration = Duration::from_secs(30);

pub(crate) type Told = Result<PagesReport, String>;

pub(crate) fn begun<'s>(scope: &'s Scope<'s, '_>, rig: &'s ReadingRig) -> ScopedJoinHandle<'s, Told> {
    scope.spawn(|| rig.read().map_err(|failure| failure.to_string()))
}

pub(crate) fn ended(reading: ScopedJoinHandle<'_, Told>) -> Told {
    reading.join().unwrap_or_else(|_broke| Err("the reading broke".to_owned()))
}

fn held(places: u32, pages: u32, holding: &[u32]) -> Tested<ReadingRig> {
    held_at(places, Arc::new(Still::default()), pages, holding)
}

pub(crate) fn held_at(places: u32, clock: Arc<dyn Clock>, pages: u32, holding: &[u32]) -> Tested<ReadingRig> {
    let rig = ReadingRig::timed(places, clock, Arc::new(Still::default()))?;
    rig.scanned("a.aa", pages)?;
    for number in holding {
        rig.lot("a.aa", *number, PageLot::Held(whole(&format!("a.aa text {number}"))))?;
    }
    rig.kit.sync()?;
    Ok(rig)
}

fn recalled(read: u64) -> PagesReport {
    PagesReport { read, ended: Some(WHY.to_owned()), ..PagesReport::default() }
}

fn until_recalled(rig: &ReadingRig) -> Occurrence {
    let line = Arc::clone(&rig.line);
    Box::new(move || until(|| line.recall().heeded()))
}

fn asked_until(rig: &ReadingRig, number: u32) -> u32 {
    let asked = rig.line.fake().asked(usize::try_from(number).unwrap_or(0));
    assert_eq!(asked, pages_of("a.aa", 1..=number));
    number
}

#[test]
fn a_recall_lets_the_pages_at_the_model_finish_and_begins_no_further_one() -> Tested {
    let rig = held(2, 9, &[2, 3])?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(3).len(), 3);
        rig.line.recall().begin(WHY);
        until(|| rig.line.recall().heeded());
        rig.line.fake().let_go("a.aa", 2);
        rig.line.fake().let_go("a.aa", 3);
        ended(reading)
    })?;
    assert_eq!((told, rig.asked()), (recalled(3), pages_of("a.aa", 1..=3)));
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", 1..=3), 6));
    Ok(())
}

#[test]
fn a_recall_publishes_what_was_read_before_it_waits_for_the_pages_at_the_model() -> Tested {
    let rig = held(2, 3, &[2])?;
    rig.drawer.at_page("a.aa", 3, until_recalled(&rig));
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(2).len(), 2);
        rig.line.recall().begin(WHY);
        until(|| rig.waiting() == 2 || reading.is_finished());
        rig.line.fake().let_go("a.aa", 2);
        ended(reading)
    })?;
    assert_eq!((told, rig.texts("a.aa")?), (recalled(2), texts_of("a.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_recall_whose_model_is_ended_keeps_what_was_read_and_blames_no_page() -> Tested {
    let rig = held(2, 9, &[2, 3])?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(3).len(), 3);
        rig.line.recall().begin(WHY);
        rig.line.fake().end();
        ended(reading)
    })?;
    assert_eq!((told, rig.line.started()), (recalled(1), 1));
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", [1]), 8));
    Ok(())
}

#[test]
fn a_model_that_is_still_loading_is_waited_for() -> Tested {
    let rig = held(1, 2, &[])?;
    rig.line.plan(0, Following::Loads);
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| rig.line.put_off() > 1);
        rig.line.plan(1, Following::Loads);
        ended(reading)
    })?;
    assert_eq!((told, rig.line.started()), (PagesReport { read: 2, ..PagesReport::default() }, 1));
    Ok(())
}

#[test]
fn a_recall_while_the_model_starts_anew_ends_the_reading_and_blames_no_page() -> Tested {
    let rig = held(1, 2, &[])?;
    rig.lot("a.aa", 2, PageLot::Ends)?;
    rig.line.plan(1, Following::Loads);
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| rig.line.put_off() > 0);
        rig.line.recall().begin(WHY);
        ended(reading)
    })?;
    assert_eq!((told, rig.line.started()), (recalled(1), 1));
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", [1]), 1));
    Ok(())
}

#[test]
fn a_recall_while_a_blank_page_is_looked_at_blames_no_page() -> Tested {
    let rig = held(1, 1, &[])?;
    rig.lot("a.aa", 1, PageLot::Ends)?;
    rig.line.fake().stranger(PageLot::Held(whole("")));
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(4).last().map(String::as_str), Some(STRANGER));
        rig.line.recall().begin(WHY);
        ended(reading)
    })?;
    assert_eq!((told, rig.waiting(), rig.line.started()), (recalled(0), 1, 4));
    Ok(())
}

#[test]
fn a_recall_while_drawing_waits_for_room_ends_the_drawing_too() -> Tested {
    let rig = held(1, 9, &[1])?;
    for number in 2..=9 {
        rig.drawer.page("a.aa", number, DrawLot::Large);
    }
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| rig.drawer.offered() == 7 || reading.is_finished());
        rig.line.recall().begin(WHY);
        until(|| rig.line.recall().heeded());
        rig.line.fake().let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!((told, rig.waiting(), rig.drawer.offered()), (recalled(1), 8, 7));
    Ok(())
}

#[test]
fn a_store_that_cannot_be_written_ends_the_reading_with_that_and_the_next_one_goes_on() -> Tested {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let rig = held_at(1, clock, 3, &[2])?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(2).len(), 2);
        let faults = &rig.kit.files.faults;
        faults.refuse_at(faults.changes());
        still.advance(PUBLISHED_EVERY);
        ended(reading)
    });
    assert!(told.clone().is_err_and(|failure| failure.contains("pages")), "{told:?}");
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (Vec::new(), 3));
    rig.lot("a.aa", 2, PageLot::Read(whole("a.aa text 2")))?;
    assert_eq!(rig.read()?.read, 3);
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", 1..=3), 0));
    Ok(())
}

#[test]
fn a_recall_before_the_first_page_reads_none() -> Tested {
    let rig = held(1, 2, &[])?;
    rig.line.recall().begin(WHY);
    assert_eq!((rig.read()?, rig.waiting(), rig.line.started()), (recalled(0), 2, 0));
    Ok(())
}

#[test]
fn what_was_read_is_published_every_thirty_seconds_while_the_reading_goes_on() -> Tested {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let rig = held_at(1, clock, 3, &[2])?;
    let before = rig.kit.collection.snapshot().manifest().number;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(2).len(), 2);
        still.advance(PUBLISHED_EVERY.saturating_sub(Duration::from_millis(1)));
        until(|| locked(&rig.heard).iter().any(|heard| heard.at_work == 1));
        assert_eq!(rig.kit.collection.snapshot().manifest().number, before);
        still.advance(Duration::from_millis(1));
        until(|| rig.waiting() == 2 || reading.is_finished());
        rig.line.fake().let_go("a.aa", 2);
        ended(reading)
    })?;
    assert_eq!((told.read, rig.kit.collection.snapshot().manifest().number), (3, before + 2));
    assert_eq!(rig.texts("a.aa")?, texts_of("a.aa", 1..=3));
    Ok(())
}

#[test]
fn a_hearer_is_told_once_a_second_what_is_read_and_how_far_the_pages_at_work_are() -> Tested {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let rig = held_at(2, clock, 4, &[2, 3, 4])?;
    let (expected, advanced) = (PagesHeard { read: 1, at_work: 2, tokens: 14 }, Cell::new(0));
    scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(3).len(), 3);
        until(|| {
            let heard = locked(&rig.heard).clone();
            if heard.len() == advanced.get() {
                rig.line.fake().sign(7);
                advanced.set(advanced.get() + 1);
                still.advance(Duration::from_secs(1));
            }
            heard.contains(&expected) || heard.len() > advanced.get() || reading.is_finished()
        });
        rig.line.fake().let_go("a.aa", 2);
        assert_eq!(rig.line.fake().asked(4).len(), 4);
        rig.line.fake().let_go("a.aa", 3);
        rig.line.fake().let_go("a.aa", 4);
        ended(reading)
    })?;
    let heard = locked(&rig.heard).clone();
    assert!(heard.contains(&expected), "{heard:?}");
    assert_eq!(heard.first().map(|first| (first.read, first.at_work)), Some((1, 2)));
    assert_eq!(heard.last(), Some(&PagesHeard { read: 4, at_work: 0, tokens: 0 }));
    assert_eq!((heard.len(), rig.waiting()), (advanced.get() + 1, 0), "once for each second and once at the end");
    Ok(())
}

#[test]
fn more_than_a_mebibyte_of_what_was_read_is_published_at_once() -> Tested {
    let rig = ReadingRig::timed(1, Arc::new(Still::default()), Arc::new(Still::default()))?;
    rig.scanned("a.aa", 4_100)?;
    for number in 1..=4_100 {
        rig.drawer.page("a.aa", number, DrawLot::Blank);
    }
    rig.kit.sync()?;
    let before = rig.kit.collection.snapshot().manifest().number;
    assert_eq!(rig.read()?.read, 4_100);
    assert_eq!((rig.kit.collection.snapshot().manifest().number, rig.waiting()), (before + 2, 0));
    Ok(())
}

#[test]
fn long_texts_are_published_once_they_pass_a_mebibyte() -> Tested {
    let rig = ReadingRig::timed(1, Arc::new(Still::default()), Arc::new(Still::default()))?;
    rig.scanned("a.aa", 8)?;
    let mut seeded = Seeded::new(8);
    for number in 1..=8 {
        let letters = (0..LONG_TEXT).map(|_| char::from(b' ' + u8::try_from(seeded.below(64)).unwrap_or(0)));
        rig.lot("a.aa", number, PageLot::Read(whole(&letters.collect::<String>())))?;
    }
    rig.kit.sync()?;
    let before = rig.kit.collection.snapshot().manifest().number;
    assert_eq!(rig.read()?.read, 8);
    assert_eq!((rig.kit.collection.snapshot().manifest().number, rig.waiting()), (before + 2, 0));
    Ok(())
}

#[test]
fn a_page_whose_document_the_store_gave_up_meanwhile_is_not_kept() -> Tested {
    let rig = held(2, 1, &[1])?;
    rig.scanned("b.aa", 1)?;
    rig.lot("b.aa", 1, PageLot::Held(whole("b.aa text 1")))?;
    rig.kit.sync()?;
    let given_up = row(&rig.kit, "a.aa")?.content;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(2).len(), 2);
        rig.kit.tree.remove("a.aa");
        for number in 1..=FOLDED {
            rig.kit.tree.put(&format!("{number}.md"), &format!("---\npages_without_text: {number}\n---\n\nmarl\n"));
            rig.kit.sync().map_err(|failure| failure.to_string())?;
        }
        let gone = rig.kit.collection.snapshot().pages().document(rig.kit.collection.working(), &given_up);
        assert_eq!(gone, Ok(None));
        rig.line.fake().let_go("a.aa", 1);
        rig.line.fake().let_go("b.aa", 1);
        ended(reading)
    })?;
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    assert_eq!((told.read, snapshot.pages().records(io, &given_up)?), (1, Vec::new()));
    assert_eq!(rig.texts("b.aa")?, texts_of("b.aa", [1]));
    assert_pages_add_up(&rig.kit, "after the reading")
}

#[test]
fn a_long_reading_that_publishes_often_keeps_the_files_of_pages_few() -> Tested {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let rig = held_at(1, clock, 13, &(1..=13).collect::<Vec<u32>>())?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        for number in 1..=12 {
            rig.line.fake().let_go("a.aa", asked_until(&rig, number));
            asked_until(&rig, number + 1);
            still.advance(PUBLISHED_EVERY);
            until(|| rig.waiting() == u64::from(13 - number) || reading.is_finished());
        }
        rig.line.fake().let_go("a.aa", 13);
        ended(reading)
    })?;
    let layers = rig.kit.collection.snapshot().manifest().pages.len();
    assert_eq!((told.read, rig.texts("a.aa")?), (13, texts_of("a.aa", 1..=13)));
    assert!(layers < 8, "{layers} files for a sync and thirteen publishings");
    Ok(())
}

#[test]
fn drawing_waits_once_sixty_four_mebibytes_of_pictures_wait_for_the_model() -> Tested {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let rig = held_at(1, clock, 9, &[1])?;
    for number in 2..=9 {
        rig.drawer.page("a.aa", number, DrawLot::Large);
    }
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        assert_eq!(rig.line.fake().asked(1).len(), 1);
        until(|| rig.drawer.offered() == 7 || reading.is_finished());
        until(|| {
            still.advance(Duration::from_secs(1));
            locked(&rig.heard).len() > LOOKS || reading.is_finished()
        });
        let drawn = (rig.drawer.given(), rig.drawer.offered());
        rig.line.fake().let_go("a.aa", 1);
        assert_eq!(drawn, (6, 7), "the first page and five pictures of 12,000,000 bytes");
        ended(reading)
    })?;
    assert_eq!((told.read, told.refused, rig.drawer.given()), (1, 8, 9));
    Ok(())
}

#[test]
fn a_reading_that_gets_no_thread_to_draw_with_ends_with_the_reason_and_leaves_the_pages_waiting() -> Tested {
    let mut rig = reading_rig(1)?;
    let converter = rig.kit.converter.take();
    rig.kit = nameless()?;
    rig.kit.converter = converter;
    rig.side_by_side = 3;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    let told = rig.read()?;
    let why = "the work broke off: no thread could be started for it: a thread name cannot hold a null byte";
    assert_eq!((told.ended.as_deref(), rig.waiting()), (Some(why), 2));
    Ok(())
}
