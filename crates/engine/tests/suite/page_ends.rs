use std::error::Error;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::access::Granted;
use sift_engine::call::{Call, Wait};
use sift_engine::config::ModelChoice;
use sift_engine::engine::{Engine, call_with};
use sift_engine::home::Home;
use sift_engine::reply::{LeftUndone, PagesByModel, PagesReading, PagesWaiting, Reply};
use sift_sched::pool::Task;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, Ticking, until};
use sift_testkit::latch::Latch;
use sift_testkit::memory::stalled_write;
use sift_testkit::reader::PageLot;
use sift_testkit::scan::scanned;
use sift_testkit::withheld::Withheld;

use crate::rig::{Gate, Tested, Unplugged, gated, options, sync, syncing, unhost};
use crate::scans::{A_SECOND, Remembered, Scans, detail, only, read_out, readers_loaded, remembered, waits};

const THREE_SCANS: [&str; 3] = ["a.bmp", "b.bmp", "c.bmp"];
const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";
const PAGES_CUT: &str = "pages were still being read: `sift sync` goes on with them";

struct Waiting {
    scans: Scans,
    engine: Engine,
    gate: Arc<Gate>,
}

fn waiting(files: &[&str]) -> Result<Waiting, Box<dyn Error>> {
    let scans = Scans::new()?;
    scans.collection("scans", files)?;
    scans.reader()?;
    let (gate, mut chosen) = (Gate::closed(), scans.options()?);
    chosen.starter = gated("sift-reading", Arc::clone(&gate));
    let engine = scans.engine_with(chosen)?;
    let synced = only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(synced.pages.reading, PagesReading::Next);
    Ok(Waiting { scans, engine, gate })
}

fn ended(reading: PagesReading) -> Result<String, Box<dyn Error>> {
    if let PagesReading::Ended(why) = reading { Ok(why) } else { Err(format!("{reading:?} is no end").into()) }
}

#[test]
fn a_scan_that_changed_since_its_sync_waits_for_the_next_and_is_named() -> Tested {
    let Waiting { scans, engine, gate } = waiting(&["a.bmp"])?;
    let place = scans.rig.dir.path().join("data").join("scans").join("a.bmp");
    fs::write(&place, scanned("b.bmp")?)?;
    gate.open();
    waits(&engine, "scans", |pages| matches!(pages.reading, PagesReading::Ended(_)));
    let seen = detail(&engine, "scans")?.pages.waiting;
    assert_eq!(seen.pages, 1);
    assert_eq!(ended(seen.reading)?, "`a.bmp` changed while it was read: sync again");
    Ok(())
}

#[test]
fn pages_whose_record_is_lost_are_noted_again_by_the_next_sync_and_read() -> Tested {
    let Waiting { scans, engine, gate } = waiting(&["a.bmp"])?;
    for layer in fs::read_dir(scans.rig.home.store("scans").join("pages"))? {
        fs::write(layer?.path(), b"no layer of pages")?;
    }
    gate.open();
    waits(&engine, "scans", |pages| *pages == PagesWaiting::default());
    assert_eq!(detail(&engine, "scans")?.pages.read, 0);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages.pages, 0);
    assert_eq!(detail(&engine, "scans")?.pages.read, 1);
    Ok(())
}

#[test]
fn a_store_that_takes_no_page_ends_the_reading_with_the_reason_and_the_next_sync_goes_on() -> Tested {
    let Remembered { scans, files } = remembered()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    files.faults.refuse_at(files.faults.changes().saturating_add(1));
    scans.fake.let_go("a.bmp", 1);
    waits(&engine, "scans", |pages| matches!(pages.reading, PagesReading::Ended(_)));
    let why = ended(detail(&engine, "scans")?.pages.waiting.reading)?;
    assert!(why.contains("refused"), "{why}");
    scans.lot("a.bmp", PageLot::Refused)?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages.pages, 0);
    Ok(())
}

#[test]
fn a_collection_without_waiting_pages_says_nothing_of_a_turn() -> Tested {
    let Waiting { scans, engine, gate } = waiting(&["a.bmp"])?;
    scans.collection("notes", &[])?;
    assert_eq!(only(&engine, "notes", Wait::Meaning)?.pages, PagesWaiting::default());
    gate.open();
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, PagesWaiting::default());
    Ok(())
}

#[test]
fn a_reading_model_taken_away_before_its_turn_is_not_started() -> Tested {
    let Waiting { scans, engine, gate } = waiting(&["a.bmp"])?;
    scans.rig.configure(|config| config.reader = ModelChoice::Without)?;
    assert_eq!(detail(&engine, "scans")?.pages.waiting.reading, PagesReading::Unset);
    scans.rig.clock.advance(A_SECOND);
    gate.open();
    until(|| !engine.idle().is_zero());
    assert_eq!(readers_loaded(&scans), 0);
    Ok(())
}

#[test]
fn a_token_is_told_that_the_reading_ended_and_not_why() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    unhost(&scans.rig);
    let chosen = scans.options()?;
    let engine = scans.engine_with(chosen)?;
    let reach = Granted::Scoped { collections: ["scans".to_owned()].into(), sync: true };
    let Reply::Synced(told) = call_with(&engine, &syncing(&["scans"], Wait::Pages), &reach)? else {
        return Err("a sync is answered with its report".into());
    };
    let told = told.into_iter().next().ok_or("one collection")?;
    assert_eq!((told.pages.pages, ended(told.pages.reading)?), (1, UNTOLD.to_owned()));
    assert_eq!(told.fault, Some(UNTOLD.to_owned()));
    Ok(())
}

#[test]
fn a_caller_that_waits_for_pages_is_answered_when_the_engine_is_stopped() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = Arc::new(scans.engine()?);
    let asking = Arc::clone(&engine);
    let caller = std::thread::spawn(move || asking.call(&syncing(&["scans"], Wait::Pages)));
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    engine.call(&Call::Stop)?;
    let answered = caller.join().map_err(|_panicked| "the caller was answered")??;
    let Reply::Synced(synced) = answered else { return Err("a sync is answered with its report".into()) };
    let one = synced.into_iter().next().ok_or("one collection")?;
    let why = "the engine was stopped while pages were read: `sift sync` goes on with them";
    assert_eq!((one.pages.pages, ended(one.pages.reading)?), (1, why.to_owned()));
    assert_eq!(one.fault, Some(format!("pages: {why}")));
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    scans.fake.let_go("a.bmp", 1);
    Ok(())
}

fn read_three() -> Result<Scans, Box<dyn Error>> {
    let scans = Scans::new()?;
    scans.collection("scans", &THREE_SCANS)?;
    scans.reader()?;
    let engine = scans.engine()?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages.pages, 0);
    read_out(&scans);
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: None });
    assert_eq!(engine.close(), Ok(LeftUndone::Nothing));
    Ok(scans)
}

fn counted(scans: &Scans, disk: &Arc<dyn Clock>, step: Duration) -> Result<PagesByModel, Box<dyn Error>> {
    let clock = Arc::new(Ticking::default());
    let shared: Arc<dyn Clock> = Arc::<Ticking>::clone(&clock);
    let home = Home::new(&scans.rig.dir.path().join("home"), Arc::new(Disk::from(Arc::clone(disk))), shared);
    unhost(&scans.rig);
    let engine = Engine::open(home, options(&scans.rig), Arc::new(Unplugged))?;
    clock.tick(step);
    let found = detail(&engine, "scans");
    clock.tick(Duration::ZERO);
    Ok(found?.pages.by_model)
}

#[test]
fn an_engine_closed_while_a_page_is_read_says_so_and_its_stores_are_free_once_the_reader_let_go() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    scans.fake.let_go("a.bmp", 1);
    read_out(&scans);
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    drop(engine);
    let still: Arc<dyn Clock> = Arc::new(Still::default());
    assert_eq!(counted(&scans, &still, Duration::ZERO)?.fault, None);
    Ok(())
}

#[test]
fn the_pages_of_each_model_are_counted_in_part_where_the_time_is_short() -> Tested {
    let scans = read_three()?;
    let still: Arc<dyn Clock> = Arc::new(Still::default());
    let whole = counted(&scans, &still, Duration::ZERO)?;
    assert_eq!((whole.models.iter().map(|each| each.pages).collect::<Vec<_>>(), whole.whole), (vec![3], true));
    let short = counted(&scans, &still, A_SECOND)?;
    assert_eq!((short.models.iter().map(|each| each.pages).sum::<u64>() < 3, short.whole), (true, false));
    assert_eq!(short.fault, None);
    Ok(())
}

#[test]
fn a_page_still_at_the_model_at_a_stop_is_let_go_and_counts_as_left() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.collection("texts", &[])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    assert_eq!(detail(&engine, "texts")?.pages.waiting, PagesWaiting::default());
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(PAGES_CUT.to_owned()) });
    read_out(&scans);
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    let waiting = detail(&engine, "scans")?.pages.waiting;
    assert_eq!((waiting.documents, waiting.pages), (1, 1));
    Ok(())
}

#[test]
fn a_stop_between_the_last_page_and_its_placing_counts_the_page_as_left() -> Tested {
    let Remembered { scans, files } = remembered()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    let keeping = stalled_write(&files.faults, "pages-");
    scans.fake.let_go("a.bmp", 1);
    until(|| keeping.met());
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(PAGES_CUT.to_owned()) });
    keeping.end();
    read_out(&scans);
    let waiting = detail(&engine, "scans")?.pages.waiting;
    assert_eq!((waiting.documents, waiting.pages), (0, 0));
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    Ok(())
}

#[test]
fn a_stop_is_answered_with_its_note_while_another_call_still_opens_a_collection() -> Tested {
    let Remembered { mut scans, files } = remembered()?;
    let withheld = Arc::new(Withheld {
        inner: files,
        name: "notes/DOUBTED",
        waiting: AtomicUsize::new(0),
        given: Latch::default(),
    });
    let Home { folder, clock, .. } = scans.rig.home.clone();
    scans.rig.home = Home::new(&folder, Arc::<Withheld>::clone(&withheld), clock);
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    let engine = Arc::new(scans.engine()?);
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    scans.collection("notes", &[])?;
    let (reloading, stopping) = (Arc::clone(&engine), Arc::clone(&engine));
    let reload = std::thread::spawn(move || reloading.call(&Call::Collections).map(drop));
    until(|| withheld.waiting.load(Ordering::SeqCst) > 0);
    let (answered, answer) = channel();
    let stop = std::thread::spawn(move || answered.send(stopping.call(&Call::Stop)).is_ok());
    let told = answer.recv_timeout(Duration::from_secs(3));
    withheld.given.release();
    reload.join().map_err(|_panicked| "the reload panicked")??;
    assert!(stop.join().map_err(|_panicked| "the stop panicked")?);
    assert_eq!(told, Ok(Ok(Reply::Stopping { note: Some(PAGES_CUT.to_owned()) })));
    scans.fake.let_go("a.bmp", 1);
    read_out(&scans);
    Ok(())
}

#[test]
fn a_stop_and_a_close_that_cut_off_a_sync_and_a_page_tell_of_both() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let mut chosen = scans.options()?;
    let standard = Arc::clone(&chosen.starter);
    chosen.starter =
        Arc::new(move |name: String, work: Task| if name == "sift-sync-notes" { Ok(()) } else { standard(name, work) });
    let engine = scans.engine_with(chosen)?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    scans.collection("notes", &[])?;
    only(&engine, "notes", Wait::Nothing)?;
    let told = "a sync of `notes` was still running and pages were still to be read: `sift sync` goes on with both";
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(told.to_owned()) });
    assert_eq!(engine.close(), Ok(LeftUndone::SyncAndPages { collections: vec!["notes".to_owned()] }));
    scans.fake.let_go("a.bmp", 1);
    Ok(())
}
