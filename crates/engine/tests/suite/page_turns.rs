use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_engine::call::{Call, Wait};
use sift_engine::launcher::start_reader;
use sift_engine::reply::{LeftUndone, ModelPages, ModelStatus, PagesReading, PagesWaiting, SyncPhase};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::reader::{PageLot, whole};
use sift_testkit::worker::Serving;

use crate::rig::{Tested, listed, refusing, status, sync};
use crate::scans::{A_SECOND, A_TURN, Scans, detail, let_go, only, read_out, text_of, waits};

const TWO_SCANS: [&str; 2] = ["a.bmp", "b.bmp"];
const DONE: PagesWaiting = PagesWaiting { documents: 0, pages: 0, reading: PagesReading::Idle };

const fn waiting(pages: u64, reading: PagesReading) -> PagesWaiting {
    PagesWaiting { documents: pages, pages, reading }
}

fn read_by(model: ContentHash, pages: u64) -> Vec<ModelPages> {
    vec![ModelPages { model: model.to_string(), pages }]
}

#[test]
fn the_pages_a_sync_found_are_read_behind_it_and_waited_for_only_when_asked() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &TWO_SCANS)?;
    TWO_SCANS.iter().try_for_each(|file| scans.hold(file))?;
    let model = scans.reader()?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Meaning)?;
    assert_eq!((synced.phase, synced.added, synced.pages.pages), (SyncPhase::Done, 2, 2));
    let held = scans.fake.asked(1);
    scans.rig.clock.advance(A_SECOND);
    assert_eq!(engine.idle(), Duration::ZERO);
    waits(&engine, "scans", |pages| *pages == waiting(2, PagesReading::Underway { at_work: 1, tokens: 0 }));
    assert_eq!(scans.fake.asked(1), held);
    scans.answer_all(&TWO_SCANS, &held)?;
    let read = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((read.pages, read.fault), (DONE, None));
    let pages = detail(&engine, "scans")?.pages;
    assert_eq!((pages.waiting, pages.read, pages.cut, pages.refused), (DONE, 2, 0, 0));
    assert_eq!((pages.by_model.models, pages.by_model.whole), (read_by(model, 2), true));
    assert!(matches!(status(&engine)?.reader, ModelStatus::Ready { .. }));
    until(|| {
        scans.rig.clock.advance(A_TURN);
        engine.rest();
        status(&engine).is_ok_and(|seen| seen.reader == ModelStatus::Unloaded)
    });
    Ok(())
}

#[test]
fn without_a_reading_model_pages_wait_and_the_next_sync_after_one_is_set_reads_them() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &TWO_SCANS)?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.pages, synced.fault), (waiting(2, PagesReading::Unset), None));
    scans.collection("notes", &[])?;
    assert_eq!(only(&engine, "notes", Wait::Pages)?.pages, DONE);
    assert_eq!(status(&engine)?.reader, ModelStatus::Unset);
    scans.reader()?;
    waits(&engine, "scans", |pages| *pages == waiting(2, PagesReading::Idle));
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, DONE);
    Ok(())
}

#[test]
fn two_collections_are_read_in_turn_by_one_worker() -> Tested {
    let scans = Scans::new()?;
    scans.collection("first", &["a.bmp", "b.bmp"])?;
    scans.collection("second", &["c.bmp"])?;
    scans.hold("a.bmp")?;
    scans.hold("b.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1).len(), 1);
    assert_eq!(detail(&engine, "second")?.pages.waiting.reading, PagesReading::Next);
    scans.rig.clock.advance(A_TURN);
    let_go(&scans.fake, &TWO_SCANS);
    waits(&engine, "second", |pages| *pages == DONE);
    let asked = scans.fake.asked(3);
    assert_eq!(asked.get(1).map(String::as_str), Some("c.bmp page 1"));
    let_go(&scans.fake, &TWO_SCANS);
    assert_eq!(only(&engine, "first", Wait::Pages)?.pages, DONE);
    assert_eq!(scans.started.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn a_sync_asked_while_a_page_is_read_is_answered_before_it() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Words)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    fs::write(folder.join("note.md"), "amber cedar")?;
    let synced = only(&engine, "scans", Wait::Meaning)?;
    assert_eq!((synced.phase, synced.added, synced.pages.pages), (SyncPhase::Done, 1, 1));
    scans.fake.let_go("a.bmp", 1);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, DONE);
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    Ok(())
}

#[test]
fn no_page_is_begun_while_another_collection_is_encoded() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &TWO_SCANS)?;
    TWO_SCANS.iter().try_for_each(|file| scans.hold(file))?;
    scans.reader()?;
    let paused = Fake::with("m", Manner { pausing_at: Some(0), ..Manner::default() });
    let served = Serving::with(scans.rig.model()?, "tok", paused)?;
    scans.rig.serve(&format!("tok@{}", served.address))?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    let asked = scans.fake.asked(1);
    scans.rig.add("notes", &scans.rig.folder("notes", &[("a.md", "amber cedar delta")])?)?;
    assert_eq!(only(&engine, "notes", Wait::Words)?.phase, SyncPhase::Meaning);
    let_go(&scans.fake, &TWO_SCANS);
    waits(&engine, "scans", |pages| *pages == waiting(1, PagesReading::Next));
    assert_eq!(scans.fake.asked(1), asked);
    for file in TWO_SCANS {
        scans.lot(file, PageLot::Refused)?;
    }
    served.resume();
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, DONE);
    assert_eq!(scans.started.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn an_engine_that_is_stopped_begins_no_page_more_and_the_next_one_reads_what_is_left() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &TWO_SCANS)?;
    TWO_SCANS.iter().try_for_each(|file| scans.hold(file))?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    let asked = scans.fake.asked(1);
    engine.call(&Call::Stop)?;
    let_go(&scans.fake, &TWO_SCANS);
    read_out(&scans);
    assert_eq!(engine.close(), Ok(LeftUndone::Nothing));
    assert_eq!(scans.fake.asked(1), asked);
    drop(engine);
    scans.collection("scans", &TWO_SCANS)?;
    let next = scans.engine()?;
    assert_eq!(only(&next, "scans", Wait::Pages)?.pages, DONE);
    assert_eq!(scans.fake.asked(2).len(), 2);
    Ok(())
}

#[test]
fn a_reader_that_cannot_start_ends_the_wait_with_its_reason() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let mut chosen = scans.options()?;
    chosen.launcher = Arc::new(start_reader);
    let engine = scans.engine_with(chosen)?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    let PagesReading::Ended(why) = synced.pages.reading else { return Err("the reading ended".into()) };
    assert_eq!(synced.fault, Some(format!("pages: {why}")));
    assert_eq!(status(&engine)?.reader, ModelStatus::Failed(why));
    Ok(())
}

#[test]
fn pages_wait_with_the_reason_where_no_thread_can_be_started_for_them() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let mut chosen = scans.options()?;
    chosen.starter = refusing("sift-reading");
    let engine = scans.engine_with(chosen)?;
    let synced = only(&engine, "scans", Wait::Meaning)?;
    let why = "no thread could be started to read pages: the test refuses to start it".to_owned();
    assert_eq!((synced.added, synced.pages), (1, waiting(1, PagesReading::Ended(why.clone()))));
    assert_eq!(synced.fault, None);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.fault, Some(format!("pages: {why}")));
    scans.rig.clock.advance(A_SECOND);
    assert_eq!(engine.idle(), A_SECOND);
    assert_eq!(engine.close(), Ok(LeftUndone::Nothing));
    Ok(())
}

#[test]
fn a_collection_removed_while_it_is_read_asks_the_reader_for_nothing_more() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &TWO_SCANS)?;
    TWO_SCANS.iter().try_for_each(|file| scans.hold(file))?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    let asked = scans.fake.asked(1);
    scans.rig.configure(|config| config.collections.clear())?;
    assert_eq!(listed(&engine)?, []);
    let_go(&scans.fake, &TWO_SCANS);
    scans.rig.clock.advance(A_TURN);
    until(|| !engine.idle().is_zero());
    assert_eq!(scans.fake.asked(1), asked);
    Ok(())
}

#[test]
fn another_reading_model_set_meanwhile_reads_what_is_left() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &TWO_SCANS)?;
    scans.hold("a.bmp")?;
    scans.hold("b.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1).len(), 1);
    scans.lot("a.bmp", PageLot::Read(whole(&text_of("a.bmp"))))?;
    scans.lot("b.bmp", PageLot::Refused)?;
    let other = scans.reader_of("other")?;
    status(&engine)?;
    scans.fake.end();
    waits(&engine, "scans", |pages| *pages == DONE);
    let pages = detail(&engine, "scans")?.pages;
    assert_eq!((pages.read, pages.refused), (1, 1));
    assert_eq!((pages.by_model.models, pages.by_model.whole), (read_by(other, 1), true));
    Ok(())
}
