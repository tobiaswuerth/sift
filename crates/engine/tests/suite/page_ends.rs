use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::time::Duration;

use sift_core::held::Asker;
use sift_core::time::Clock;
use sift_engine::access::Granted;
use sift_engine::call::Call;
use sift_engine::config::{ModelChoice, Origin};
use sift_engine::engine::{Engine, call_with};
use sift_engine::home::Home;
use sift_engine::page_reply::{PagesByModel, PagesReading, PagesTold};
use sift_engine::reply::{LeftUndone, Reply, Synced};
use sift_sched::pool::Task;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, Ticking, until};
use sift_testkit::latch::Latch;
use sift_testkit::memory::{refuse_a_write, stalled_write};
use sift_testkit::reader::{PageLot, STRANGER, being_written, whole};
use sift_testkit::withheld::Withheld;

use crate::remote::remote;
use crate::rig::{Gate, Tested, Unplugged, Wait, gated, options, settled, status, syncing, unhost};
use crate::scans::{
    A_SECOND, Remembered, Scans, detail, held_scans, only, read_out, readers_loaded, reading_alone, remembered,
    until_pages_are_written, waits, whole_pages,
};
use sift_sync::HeldBack;

const THREE_SCANS: [&str; 3] = ["a.bmp", "b.bmp", "c.bmp"];
const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";
const PAGES_CUT: &str = "pages were still being read: `sift sync` goes on with them";

fn ended(reading: PagesReading) -> Result<String, Box<dyn Error>> {
    if let PagesReading::Ended(why) = reading { Ok(why) } else { Err(format!("{reading:?} is no end").into()) }
}

#[test]
fn a_store_that_takes_no_page_ends_the_reading_with_the_reason_and_the_next_sync_goes_on() -> Tested {
    let Remembered { scans, files } = remembered()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    refuse_a_write(&files.faults, "pages-");
    scans.fake.let_go("a.bmp", 1);
    read_out(&scans);
    let seen = detail(&engine, "scans")?;
    let why = seen.last.and_then(|last| last.fault).ok_or("a sync that failed")?;
    assert!(why.contains("refused"), "{why}");
    assert_eq!(seen.pages.told, held_scans(1, PagesReading::Idle), "{why}");
    scans.lot("a.bmp", PageLot::Read(whole("slate")))?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, whole_pages(1));
    Ok(())
}

#[test]
fn a_reading_model_taken_away_before_a_sync_begins_is_not_started_and_the_scan_enters_with_its_text() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let (gate, mut chosen) = (Gate::closed(), scans.options()?);
    chosen.starter = gated("sift-sync", Arc::clone(&gate));
    let engine = scans.engine_with(chosen)?;
    only(&engine, "scans", Wait::Nothing)?;
    scans.rig.configure(|config| config.reader = ModelChoice::Without)?;
    status(&engine)?;
    gate.open();
    waits(&engine, "scans", |pages| pages.owed.pages == 1);
    let told = detail(&engine, "scans")?.pages.told;
    assert_eq!((told.reading, told.held), (PagesReading::Unset, HeldBack::default()));
    assert_eq!(readers_loaded(&scans), 0);
    Ok(())
}

#[test]
fn a_collection_that_moves_to_another_engine_while_it_is_read_is_read_no_further() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    let moved = Origin::Remote(remote());
    scans.rig.configure(|config| drop(config.collections.insert("scans".to_owned(), moved)))?;
    engine.call(&Call::Collections)?;
    read_out(&scans);
    scans.rig.configure(|config| drop(config.collections.insert("scans".to_owned(), Origin::Folder(folder))))?;
    let gone = PagesReading::Recalled("the collection was removed: its pages are read no further".to_owned());
    assert_eq!(detail(&engine, "scans")?.pages.told, held_scans(1, gone));
    scans.fake.let_go("a.bmp", 1);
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
    let Reply::Synced(told) = call_with(&engine, &syncing(&["scans"], Wait::Pages), &reach, &Asker::default())? else {
        return Err("a sync is answered with its report".into());
    };
    let told = told.into_iter().next().ok_or("one collection")?;
    assert_eq!((told.pages.held.pages_left, ended(told.pages.reading)?), (1, UNTOLD.to_owned()));
    assert_eq!(told.fault, Some(UNTOLD.to_owned()));
    Ok(())
}

fn stopped_beside(reach: Granted) -> Result<Synced, Box<dyn Error>> {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = Arc::new(scans.engine()?);
    let asking = Arc::clone(&engine);
    let caller =
        std::thread::spawn(move || call_with(&asking, &syncing(&["scans"], Wait::Pages), &reach, &Asker::default()));
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    reading_alone(&engine);
    engine.call(&Call::Stop)?;
    let answered = caller.join().map_err(|_panicked| "the caller was answered")??;
    let Reply::Synced(synced) = answered else { return Err("a sync is answered with its report".into()) };
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    scans.fake.let_go("a.bmp", 1);
    Ok(synced.into_iter().next().ok_or("one collection")?)
}

#[test]
fn a_caller_that_waits_for_pages_is_answered_when_the_engine_is_stopped() -> Tested {
    let token = Granted::Scoped { collections: ["scans".to_owned()].into(), sync: true };
    for reach in [Granted::Everything, token] {
        let one = stopped_beside(reach)?;
        let why = "the engine was stopped while pages were read: `sift sync` goes on with them";
        let stopped = "the engine stopped while a sync was running: run `sift sync` again to finish it";
        assert_eq!(
            (one.pages, one.fault.as_deref()),
            (held_scans(1, PagesReading::Recalled(why.to_owned())), Some(stopped))
        );
    }
    Ok(())
}

#[test]
fn a_stop_does_not_wait_for_a_model_that_is_asked_whether_it_reads_a_blank_page() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.lot("a.bmp", PageLot::Ends)?;
    scans.fake.stranger(PageLot::Held(whole("")));
    scans.reader()?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(being_written(&scans.fake, 1), [STRANGER], "the page itself ends the model before it is written");
    engine.call(&Call::Stop)?;
    settled(&engine);
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    scans.fake.end();
    Ok(())
}

fn read_three() -> Result<Scans, Box<dyn Error>> {
    let scans = Scans::new()?;
    scans.collection("scans", &THREE_SCANS)?;
    scans.reader()?;
    let engine = scans.engine()?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, whole_pages(3));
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
    only(&engine, "texts", Wait::Pages)?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    assert_eq!(detail(&engine, "texts")?.pages.told, PagesTold::default());
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(PAGES_CUT.to_owned()) });
    read_out(&scans);
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    let told = detail(&engine, "scans")?.pages.told;
    assert_eq!(told.held, HeldBack { documents: 1, pages_left: 1 });
    Ok(())
}

#[test]
fn a_scan_whose_last_page_was_read_as_the_stop_came_still_enters_and_the_close_names_nothing_left() -> Tested {
    let Remembered { scans, files } = remembered()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    until_pages_are_written(&files);
    let keeping = stalled_write(&files.faults, "pages-");
    scans.fake.let_go("a.bmp", 1);
    until(|| keeping.met());
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(PAGES_CUT.to_owned()) });
    keeping.end();
    read_out(&scans);
    let told = detail(&engine, "scans")?.pages.told;
    assert_eq!(told.held, HeldBack::default());
    assert_eq!(engine.close(), Ok(LeftUndone::Nothing));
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
