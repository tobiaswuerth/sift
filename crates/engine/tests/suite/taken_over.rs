use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;

use sift_engine::call::{Call, Wait};
use sift_engine::config::ModelChoice;
use sift_engine::engine::Engine;
use sift_engine::reply::{Status, SyncPhase, Synced};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::corners::failing_engine;
use crate::loading::UNSET;
use crate::rig::{Gate, Rig, Tested, Unplugged, gated, options, served_by, settled, status, sync};
use crate::yielding::{NOTES, finished};

struct Shelf {
    rig: Rig,
    folder: PathBuf,
}

impl Shelf {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let rig = Rig::new()?;
        let folder = rig.folder("notes", &NOTES)?;
        rig.add("notes", &folder)?;
        Ok(Self { rig, folder })
    }

    fn paused(&self) -> Result<Serving, Box<dyn std::error::Error>> {
        self.worker(Manner { pausing_at: Some(0), ..Manner::default() })
    }

    fn worker(&self, manner: Manner) -> Result<Serving, Box<dyn std::error::Error>> {
        let served = Serving::with("tok", WorkerScript::new(Fake::with("m", manner)))?;
        served_by(&self.rig, &served)?;
        Ok(served)
    }

    fn put(&self, name: &str, text: &str) -> Tested {
        Ok(fs::write(self.folder.join(name), text)?)
    }
}

type Waiting = JoinHandle<Result<Vec<Synced>, String>>;

fn waiting(engine: &Arc<Engine>, wait: Wait) -> Waiting {
    let asking = Arc::clone(engine);
    std::thread::spawn(move || sync(&asking, &[], wait).map_err(|error| error.to_string()))
}

fn heard(waiting: Waiting) -> Result<Synced, Box<dyn std::error::Error>> {
    let told = waiting.join().map_err(|_broke| "the caller broke off")??;
    Ok(told.into_iter().find(|one| one.name == "notes").ok_or("the collection `notes`")?)
}

fn words(engine: &Engine) -> Result<Synced, Box<dyn std::error::Error>> {
    Ok(sync(engine, &["notes"], Wait::Words)?.into_iter().next().ok_or("one collection")?)
}

fn counts(told: &Synced) -> (u64, u64, Option<String>) {
    (told.added, told.unchanged, told.fault.clone())
}

#[test]
fn who_waits_for_a_sync_that_gives_way_waits_on_and_hears_what_that_sync_did_and_no_fault() -> Tested {
    let shelf = Shelf::new()?;
    let served = shelf.paused()?;
    let engine = Arc::new(shelf.rig.engine()?);
    let first = waiting(&engine, Wait::Meaning);
    until(|| !served.asked().is_empty());
    shelf.put("d.md", "nectar orchid pebble quartz")?;
    assert_eq!(counts(&words(&engine)?), (1, 3, None));
    shelf.put("e.md", "raven saffron tundra umber")?;
    assert_eq!(counts(&words(&engine)?), (1, 4, None));
    served.resume();
    let told = heard(first)?;
    assert_eq!((counts(&told), told.phase, told.encoded), ((3, 0, None), SyncPhase::Done, 5));
    let last = finished(&engine)?;
    assert_eq!((counts(&last), last.encoded), ((1, 4, None), 5));
    Ok(())
}

#[test]
fn what_a_sync_encoded_before_it_gave_way_is_counted_for_who_waited_for_it() -> Tested {
    let shelf = Shelf::new()?;
    shelf.put("d.md", "nectar orchid pebble quartz")?;
    let served = shelf.worker(Manner { pausing_at: Some(1), ..Manner::default() })?;
    let engine = Arc::new(shelf.rig.engine()?);
    let first = waiting(&engine, Wait::Meaning);
    until(|| served.asked().len() == 2);
    words(&engine)?;
    served.resume();
    let told = heard(first)?;
    assert_eq!((counts(&told), told.encoded), ((4, 0, None), 4));
    assert_eq!(finished(&engine)?.encoded, 3);
    Ok(())
}

#[test]
fn a_fault_of_the_sync_that_took_over_is_told_with_what_the_first_one_did() -> Tested {
    let shelf = Shelf::new()?;
    let served = shelf.paused()?;
    let engine = Arc::new(shelf.rig.engine()?);
    let first = waiting(&engine, Wait::Meaning);
    until(|| !served.asked().is_empty());
    words(&engine)?;
    shelf.rig.configure(|config| {
        config.model = ModelChoice::Open;
        (config.agent, config.agent_certificate) = (None, None);
    })?;
    assert_eq!(counts(&finished(&engine)?), (0, 3, Some(UNSET.to_owned())));
    assert_eq!(counts(&heard(first)?), (3, 0, Some(UNSET.to_owned())));
    served.resume();
    Ok(())
}

struct Failed {
    shelf: Shelf,
    served: Serving,
    engine: Arc<Engine>,
    first: Waiting,
}

fn failed_merges(taken_over: usize) -> Result<Failed, Box<dyn std::error::Error>> {
    let shelf = Shelf::new()?;
    let (failing, armed) = failing_engine(&shelf.rig)?;
    let engine = Arc::new(failing);
    words(&engine)?;
    settled(&engine);
    let served = shelf.paused()?;
    shelf.put("a.md", "nectar orchid pebble quartz")?;
    armed.removals.store(true, Ordering::SeqCst);
    let first = waiting(&engine, Wait::Meaning);
    until(|| !served.asked().is_empty());
    for _ in 0..taken_over {
        words(&engine)?;
    }
    armed.removals.store(false, Ordering::SeqCst);
    Ok(Failed { shelf, served, engine, first })
}

#[test]
fn a_fault_of_syncs_that_gave_way_is_told_once_to_who_waited_for_the_first() -> Tested {
    for taken_over in [1, 2] {
        let Failed { shelf: _shelf, served, engine, first } = failed_merges(taken_over)?;
        served.resume();
        let told = heard(first)?;
        let fault = told.fault.ok_or("the fault of the first sync")?;
        assert!(fault.starts_with("merging: ") && fault.ends_with(": the disk refuses"), "{fault}");
        assert_eq!(fault.matches("the disk refuses").count(), 1, "{fault}");
        let last = finished(&engine)?;
        assert_eq!((told.changed, told.encoded, last.changed, last.fault), (1, 3, 0, None));
    }
    Ok(())
}

#[test]
fn a_stop_tells_who_waits_on_that_the_engine_stopped_and_what_its_sync_did() -> Tested {
    let Failed { shelf: _shelf, served, engine, first } = failed_merges(1)?;
    engine.call(&Call::Stop)?;
    let told = heard(first)?;
    let stopped = told.fault.as_deref() == Some(crate::rig::STOPPED_SYNC);
    assert_eq!((stopped, told.phase, told.changed, told.encoded), (true, SyncPhase::Meaning, 1, 0));
    served.resume();
    settled(&engine);
    Ok(())
}

fn beside_a_held_one(shelf: &Shelf, gate: &Arc<Gate>) -> Result<Arc<Engine>, Box<dyn std::error::Error>> {
    let tides = shelf.rig.folder("tides", &[("harbor.md", "the harbor log lists the tides")])?;
    shelf.rig.add("tides", &tides)?;
    let mut chosen = options(&shelf.rig);
    chosen.starter = gated("sift-sync-tides", Arc::clone(gate));
    Ok(Arc::new(Engine::open(shelf.rig.home.clone(), chosen, Arc::new(Unplugged))?))
}

#[test]
fn who_waits_for_words_alone_hears_its_own_sync_however_late_another_collection_is() -> Tested {
    let shelf = Shelf::new()?;
    let served = shelf.paused()?;
    let gate = Gate::closed();
    let engine = beside_a_held_one(&shelf, &gate)?;
    let first = waiting(&engine, Wait::Words);
    until(|| !served.asked().is_empty());
    words(&engine)?;
    served.resume();
    sync(&engine, &["notes"], Wait::Pages)?;
    gate.open();
    let told = heard(first)?;
    assert_eq!((counts(&told), told.phase, told.encoded), ((3, 0, None), SyncPhase::Meaning, 0));
    settled(&engine);
    Ok(())
}

#[test]
fn a_later_sync_takes_no_ones_report_away_who_still_waits_for_another_collection() -> Tested {
    let shelf = Shelf::new()?;
    let served = shelf.paused()?;
    served.resume();
    let gate = Gate::closed();
    let engine = beside_a_held_one(&shelf, &gate)?;
    let first = waiting(&engine, Wait::Meaning);
    let ended = |seen: Status| seen.collections.iter().any(|one| one.last.is_some());
    until(|| status(&engine).is_ok_and(ended));
    shelf.put("d.md", "nectar orchid pebble quartz")?;
    let later = sync(&engine, &["notes"], Wait::Pages)?;
    assert_eq!(later.first().map(counts), Some((1, 3, None)));
    gate.open();
    let told = heard(first)?;
    assert_eq!((counts(&told), told.phase, told.encoded), ((3, 0, None), SyncPhase::Done, 3));
    settled(&engine);
    Ok(())
}

#[test]
fn a_sync_that_waits_behind_the_merge_of_another_is_told_as_not_begun() -> Tested {
    let shelf = Shelf::new()?;
    let (failing, armed) = failing_engine(&shelf.rig)?;
    let engine = Arc::new(failing);
    words(&engine)?;
    settled(&engine);
    let gate = Gate::closed();
    armed.gate.get_or_init(|| Arc::clone(&gate));
    shelf.put("a.md", "nectar orchid pebble quartz")?;
    let merging = heard(waiting(&engine, Wait::Meaning))?;
    assert_eq!((merging.phase, merging.changed), (SyncPhase::Done, 1));
    shelf.put("d.md", "raven saffron tundra umber")?;
    let queued = sync(&engine, &[], Wait::Nothing)?.into_iter().next().ok_or("one collection")?;
    assert_eq!((queued.phase, queued.changed, counts(&queued)), (SyncPhase::Words, 0, (0, 0, None)));
    gate.open();
    assert_eq!(counts(&finished(&engine)?), (1, 3, None));
    Ok(())
}
