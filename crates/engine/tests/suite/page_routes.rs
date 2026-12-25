use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use sift_encode::worker::Program;
use sift_encode::{PageReader, WorkerFault, WorkerPatience};
use sift_engine::call::Wait;
use sift_engine::config::ModelChoice;
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, PagesReading, PagesWaiting};
use sift_model::libraries::ModelRoute;
use sift_model::reading_folder::ReadingFolder;
use sift_testkit::clock::until;
use sift_testkit::reader::{PageLot, whole};
use sift_testkit::scan::{scanned, started};

use crate::rig::{Tested, answered, searching, status};
use crate::scans::{Scans, only, text_of};

const NO_ENGINE: &str = "no engine of this reader is built";

fn unbuilt(scans: &Scans) -> Result<Engine, Box<dyn Error>> {
    let mut chosen = scans.options()?;
    let launch = started(Arc::clone(&scans.fake), Arc::clone(&scans.started));
    let start = move |program: &Program,
                      model: &ReadingFolder,
                      patience: &WorkerPatience|
          -> Result<Arc<dyn PageReader>, WorkerFault> {
        if program.route == ModelRoute::Cpu {
            launch(program, model, patience)
        } else {
            Err(WorkerFault::Ended(NO_ENGINE.to_owned()))
        }
    };
    chosen.launcher = Arc::new(start);
    scans.engine_with(chosen)
}

#[test]
fn a_reading_model_whose_route_does_not_load_steps_down_and_status_and_a_sync_that_waits_say_why() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &["a.bmp"])?;
    scans.collection("notes", &[])?;
    scans.reader()?;
    scans.rig.configure(|config| config.route = Some(ModelRoute::TensorRt))?;
    let engine = unbuilt(&scans)?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    let ModelStatus::Ready { device, note: Some(note) } = status(&engine)?.reader else {
        return Err("a reader that runs by a step down".into());
    };
    assert_eq!(device, "cpu");
    assert!(note.starts_with("set to tensorrt, runs on cpu: ") && note.ends_with(NO_ENGINE), "{note}");
    let said = Some(format!("the reader is {note}"));
    assert_eq!((synced.pages, synced.fault, &synced.note), (PagesWaiting::default(), None, &said));
    assert_eq!(only(&engine, "notes", Wait::Pages)?.note, None);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.note, None);
    scans.lot("b.bmp", PageLot::Read(whole(&text_of("b.bmp"))))?;
    fs::write(folder.join("b.bmp"), scanned("b.bmp")?)?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.note, said);
    assert_eq!(only(&engine, "scans", Wait::Meaning)?.note, None);
    fs::remove_file(folder.join("b.bmp"))?;
    scans.lot("c.bmp", PageLot::Read(whole(&text_of("c.bmp"))))?;
    fs::write(folder.join("c.bmp"), scanned("c.bmp")?)?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.note, said);
    scans.rig.configure(|config| config.reader = ModelChoice::Without)?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.note, None);
    Ok(())
}

#[test]
fn a_search_is_whole_whatever_route_the_reader_runs_on_and_the_status_tells_of_it() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    scans.rig.configure(|config| config.route = Some(ModelRoute::TensorRt))?;
    let engine = unbuilt(&scans)?;
    let synced = only(&engine, "scans", Wait::Meaning)?;
    assert_eq!((synced.pages.pages, synced.fault), (1, None));
    until(|| status(&engine).is_ok_and(|status| matches!(status.reader, ModelStatus::Ready { .. })));
    let answer = answered(&engine, &searching(&[&text_of("a.bmp")], &["scans"], 1_000))?;
    assert_eq!(answer.partial, None);
    let ModelStatus::Ready { note, .. } = status(&engine)?.reader else { return Err("a reader that runs".into()) };
    assert_eq!(note, Some(format!("set to tensorrt, runs on cpu: {NO_ENGINE}")));
    Ok(())
}

#[test]
fn a_reading_on_a_slower_route_that_ends_early_tells_its_reason_and_the_step_down() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.lot("a.bmp", PageLot::Ends)?;
    scans.fake.stranger(PageLot::Ends);
    scans.reader()?;
    scans.rig.configure(|config| config.route = Some(ModelRoute::TensorRt))?;
    let synced = only(&unbuilt(&scans)?, "scans", Wait::Pages)?;
    let PagesReading::Ended(why) = synced.pages.reading else { return Err("a reading that ended".into()) };
    assert!(!why.contains("runs on cpu"), "{why}");
    assert_eq!((synced.pages.pages, synced.fault), (1, Some(format!("pages: {why}"))));
    let note = synced.note.unwrap_or_default();
    assert!(note.starts_with("the reader is set to tensorrt, runs on cpu: "), "{note}");
    Ok(())
}

#[test]
fn the_engine_goes_by_the_names_of_the_packages_and_leaves_their_contents_to_the_worker() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let folder = scans.rig.home.read()?.reader.package().cloned().ok_or("the reader's folder")?;
    for held in fs::read_dir(folder)? {
        fs::write(held?.path().join("cpu").join("weights.safetensors"), "other weights")?;
    }
    let synced = only(&scans.engine()?, "scans", Wait::Pages)?;
    assert_eq!((synced.pages, synced.fault), (PagesWaiting::default(), None));
    Ok(())
}

fn lone_reader(folder: &Path) -> Result<(), Box<dyn Error>> {
    for held in fs::read_dir(folder)? {
        let path = held?.path();
        if fs::read_to_string(path.join("package.json"))?.contains("\"layout\"") {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

#[test]
fn a_reading_model_that_lost_a_part_since_it_was_set_leaves_the_pages_waiting_and_names_the_part() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let folder = scans.rig.home.read()?.reader.package().cloned().ok_or("the reader's folder")?;
    lone_reader(&folder)?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    let PagesReading::Ended(why) = synced.pages.reading else { return Err("a reading that ended".into()) };
    let lacking =
        format!("the model did not start: `{}` holds no whole reading model, as it lacks a layout", folder.display());
    assert!(why.contains(&lacking), "{why}");
    assert_eq!((synced.pages.pages, synced.fault), (1, Some(format!("pages: {why}"))));
    let ModelStatus::Failed(told) = status(&engine)?.reader else { return Err("a reader that failed".into()) };
    assert!(told.contains(&lacking), "{told}");
    Ok(())
}
