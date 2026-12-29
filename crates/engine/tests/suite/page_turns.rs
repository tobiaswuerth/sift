use std::fs;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::Asker;
use sift_core::time::Deadline;
use sift_engine::access::Rights;
use sift_engine::call::{Call, Wait};
use sift_engine::engine::{Options, call_with};
use sift_engine::page_reply::{ModelPages, PagesReading, PagesTold};
use sift_engine::reply::{LeftUndone, ModelStatus, Reply, SyncPhase};
use sift_model::layout_package::LayoutPackage;
use sift_model::package::Trust;
use sift_proto::agent::HostingStands;
use sift_proto::worker::ModelKind;
use sift_testkit::clock::until;
use sift_testkit::reader::{PageLot, being_written, whole};

use crate::agents::told_model;
use crate::rig::{Gate, NO_OWN_AGENT, Tested, listed, status, sync, syncing, unhost};
use crate::scans::{
    A_SECOND, ModelOrder, Scans, detail, folder_of, held_scans, let_go, model_orders, only, read_out, readers_loaded,
    text_of, waits, whole_pages,
};
use crate::tokens::scoped;
use crate::toldagent::ToldAgent;
use sift_store::totals::PageSum;
use sift_sync::HeldBack;

const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";
const TWO_SCANS: [&str; 2] = ["a.bmp", "b.bmp"];
const UNDERWAY: PagesReading = PagesReading::Underway { finished: 0, pictures_wait: None };

fn sorted(mut pages: Vec<String>) -> Vec<String> {
    pages.sort();
    pages
}

fn owed(pages: u64, reading: PagesReading) -> PagesTold {
    PagesTold { owed: PageSum { documents: pages, pages }, reading, ..PagesTold::default() }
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
    assert_eq!((synced.phase, synced.added, synced.pages), (SyncPhase::Pages, 0, held_scans(2, UNDERWAY)));
    let held = sorted(scans.fake.asked(2));
    assert_eq!(held, ["a.bmp page 1", "b.bmp page 1"]);
    scans.rig.clock.advance(A_SECOND);
    assert_eq!(engine.idle(), Duration::ZERO);
    assert_eq!(detail(&engine, "scans")?.pages.told, held_scans(2, UNDERWAY));
    assert_eq!(sorted(scans.fake.asked(1)), held);
    scans.answer_all(&TWO_SCANS)?;
    waits(&engine, "scans", |pages| *pages == whole_pages(2));
    let last = detail(&engine, "scans")?.last.ok_or("a sync that ended")?;
    assert_eq!((last.added, last.fault), (2, None));
    let pages = detail(&engine, "scans")?.pages;
    assert_eq!((pages.told.held, pages.read, pages.cut, pages.refused), (HeldBack::default(), 2, 0, 0));
    assert_eq!((pages.by_model.models, pages.by_model.whole), (read_by(model, 2), true));
    assert!(matches!(status(&engine)?.reader, ModelStatus::Ready { .. }));
    Ok(())
}

#[test]
fn without_a_reading_model_pages_wait_and_the_next_sync_after_one_is_set_reads_them() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &TWO_SCANS)?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.pages, synced.fault), (owed(2, PagesReading::Unset), None));
    scans.collection("notes", &[])?;
    assert_eq!(only(&engine, "notes", Wait::Pages)?.pages, PagesTold::default());
    assert_eq!(status(&engine)?.reader, ModelStatus::Unset);
    scans.reader()?;
    assert_eq!(detail(&engine, "scans")?.pages.told, owed(2, PagesReading::Idle));
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, whole_pages(2));
    Ok(())
}

#[test]
fn two_collections_are_read_side_by_side_by_one_worker() -> Tested {
    let scans = Scans::new()?;
    scans.collection("first", &["a.bmp"])?;
    scans.collection("second", &["c.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    waits(&engine, "second", |pages| *pages == whole_pages(1));
    assert_eq!(detail(&engine, "first")?.pages.told, held_scans(1, UNDERWAY));
    scans.fake.let_go("a.bmp", 1);
    waits(&engine, "first", |pages| *pages == whole_pages(1));
    assert_eq!(readers_loaded(&scans), 1);
    Ok(())
}

#[test]
fn a_sync_asked_while_pages_are_read_finds_what_is_new_and_goes_on_with_what_is_left() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &TWO_SCANS)?;
    scans.hold("b.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    assert!(!only(&engine, "scans", Wait::Words)?.pages.taken_up);
    until(|| detail(&engine, "scans").is_ok_and(|seen| seen.pages.read == 1));
    assert_eq!(scans.fake.asked(2).len(), 2);
    fs::write(folder.join("note.md"), "amber cedar")?;
    let synced = only(&engine, "scans", Wait::Meaning)?;
    let again = PagesTold { taken_up: true, ..held_scans(1, UNDERWAY) };
    assert_eq!((synced.phase, synced.added, synced.pages), (SyncPhase::Pages, 1, again));
    scans.lot("b.bmp", PageLot::Read(whole(&text_of("b.bmp"))))?;
    scans.fake.let_go("b.bmp", 1);
    waits(&engine, "scans", |pages| pages.held == HeldBack::default());
    let first = scans.fake.asked(2).into_iter().filter(|page| page == "a.bmp page 1").count();
    assert_eq!(first, 1, "what was read is not read again");
    Ok(())
}

#[test]
fn whoever_waits_for_the_pages_of_a_sync_waits_on_when_another_sync_calls_its_reading_back() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = Arc::new(scans.engine()?);
    let asking = Arc::clone(&engine);
    let waiter = std::thread::spawn(move || asking.call(&syncing(&["scans"], Wait::Pages)));
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    let second = only(&engine, "scans", Wait::Meaning)?;
    assert!(second.pages.taken_up);
    scans.lot("a.bmp", PageLot::Read(whole(&text_of("a.bmp"))))?;
    scans.fake.let_go("a.bmp", 1);
    let answered = waiter.join().map_err(|_panicked| "the caller was answered")??;
    let Reply::Synced(told) = answered else { return Err("a sync is answered with its report".into()) };
    let told = told.into_iter().next().ok_or("one collection")?;
    assert_eq!((told.added, told.fault), (1, None));
    assert_eq!(told.pages, PagesTold { taken_up: true, ..whole_pages(1) });
    Ok(())
}

#[test]
fn a_reading_that_waits_for_room_for_its_model_says_so() -> Tested {
    let agent = ToldAgent::default();
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    let folder = folder_of(&scans, "one")?;
    unhost(&scans.rig);
    let gate = Gate::closed();
    agent.hold_calls(&gate);
    let chosen = Options { agent: agent.own(), ..scans.options()? };
    let engine = scans.engine_with(chosen)?;
    only(&engine, "scans", Wait::Meaning)?;
    let why = "another program holds the memory";
    let clock = scans.rig.clock.as_ref();
    let files = scans.rig.home.files.as_ref();
    let deadline = Deadline::within(clock, Duration::from_secs(9));
    let layout = LayoutPackage::open(files, folder.layout(), Trust::Name, deadline)?.name();
    let wanted = held_scans(1, PagesReading::Waiting(why.to_owned()));
    for package in [layout, folder.name()] {
        told_model(&agent, package, None, HostingStands::Awaited, why);
        waits(&engine, "scans", |pages| *pages == wanted);
        told_model(&agent, package, None, HostingStands::In, "");
        waits(&engine, "scans", |pages| *pages == held_scans(1, UNDERWAY));
    }
    let unable = "no device of this agent holds it";
    told_model(&agent, layout, None, HostingStands::Out, unable);
    waits(&engine, "scans", |pages| *pages == held_scans(1, PagesReading::Ended(unable.to_owned())));
    told_model(&agent, layout, None, HostingStands::Awaited, why);
    waits(&engine, "scans", |pages| *pages == wanted);
    let asked = only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(asked.pages, PagesTold { taken_up: true, ..wanted });
    let reach = scoped(&["scans"], Rights { sync: true });
    let Reply::Synced(told) = call_with(&engine, &syncing(&["scans"], Wait::Meaning), &reach, &Asker::default())?
    else {
        return Err("a sync is answered with its report".into());
    };
    let told: Vec<PagesReading> = told.into_iter().map(|one| one.pages.reading).collect();
    assert_eq!(told, [PagesReading::Waiting(UNTOLD.to_owned())], "a token hears that it waits and not for what");
    engine.call(&Call::Stop)?;
    gate.open();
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
    let asked = sorted(being_written(&scans.fake, 2));
    engine.call(&Call::Stop)?;
    read_out(&scans);
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    assert_eq!(sorted(scans.fake.asked(0)), asked);
    drop(engine);
    for file in TWO_SCANS {
        scans.lot(file, PageLot::Read(whole(&text_of(file))))?;
    }
    let next = scans.engine()?;
    assert_eq!(only(&next, "scans", Wait::Pages)?.pages, whole_pages(2));
    assert_eq!(sorted(scans.fake.asked(0)), asked, "the layouts that were read are kept");
    Ok(())
}

#[test]
fn a_reader_that_cannot_start_ends_the_wait_with_its_reason() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    unhost(&scans.rig);
    let chosen = scans.options()?;
    let engine = scans.engine_with(chosen)?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    let PagesReading::Ended(why) = synced.pages.reading else { return Err("the reading ended".into()) };
    assert_eq!(why, NO_OWN_AGENT);
    assert_eq!(synced.fault, Some(format!("pages: {why}")));
    assert_eq!(status(&engine)?.reader, ModelStatus::Unanswered(NO_OWN_AGENT.to_owned()));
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
    let asked = scans.fake.asked(2);
    scans.rig.configure(|config| config.collections.clear())?;
    assert_eq!(listed(&engine)?, []);
    let_go(&scans.fake, &TWO_SCANS);
    scans.rig.clock.advance(A_SECOND);
    until(|| !engine.idle().is_zero());
    assert_eq!(scans.fake.asked(1), asked);
    Ok(())
}

#[test]
fn another_reading_model_set_meanwhile_calls_the_reading_back_and_reads_what_is_left_with_the_next_sync() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &TWO_SCANS)?;
    TWO_SCANS.iter().try_for_each(|file| scans.hold(file))?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(2).len(), 2);
    let other = scans.reader_of("other")?;
    status(&engine)?;
    let replaced = PagesReading::Recalled("another reading model was set: sync again to read with it".to_owned());
    waits(&engine, "scans", |pages| *pages == held_scans(2, replaced.clone()));
    let last = detail(&engine, "scans")?.last.ok_or("a sync that ended")?;
    assert_eq!((last.pages, last.fault), (held_scans(2, replaced), None), "a recall is no fault");
    for file in TWO_SCANS {
        scans.lot(file, PageLot::Read(whole(&text_of(file))))?;
    }
    let_go(&scans.fake, &TWO_SCANS);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, whole_pages(2));
    let pages = detail(&engine, "scans")?.pages;
    assert_eq!((pages.read, pages.refused), (2, 0));
    assert_eq!((pages.by_model.models, pages.by_model.whole), (read_by(other, 2), true));
    let each_once = [ModelKind::Layout, ModelKind::Reading, ModelKind::Layout, ModelKind::Reading];
    let loads: Vec<ModelOrder> =
        model_orders(&scans).into_iter().filter(|order| matches!(order, ModelOrder::Loaded(_))).collect();
    assert_eq!(loads, each_once.map(ModelOrder::Loaded));
    Ok(())
}
