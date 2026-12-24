use std::error::Error;
use std::fs;
use std::sync::Arc;

use serde_json::{Value, json};
use sift_engine::config::ModelChoice;
use sift_engine::engine::Options;
use sift_engine::reply::{ModelPages, PagesByModel, PagesKnown, PagesReading, PagesWaiting, Reply, SyncPhase, Synced};
use sift_serve::host::DoorWaits;
use sift_serve::wire::printed::shown;
use sift_testkit::programs::CONVERT_WORKER;
use sift_testkit::reader::{PageLot, ReaderFake, whole};
use sift_testkit::scan::{copy_folder, one_by_one, scanned, started};
use sift_testkit::tiny::{TinyModel, packaged};

use crate::far::sync_call;
use crate::replies::{assert_round, synced};
use crate::rig::{Rig, Tested, at, far, folders, hosted, options};

pub(crate) const fn waiting(reading: PagesReading) -> PagesWaiting {
    PagesWaiting { documents: 2, pages: 40, reading }
}

pub(crate) fn known_pages() -> PagesKnown {
    let models = vec![ModelPages { model: "kit".to_owned(), pages: 61 }];
    PagesKnown {
        waiting: waiting(PagesReading::Next),
        read: 60,
        cut: 1,
        refused: 2,
        left_out: 5,
        by_model: PagesByModel { models, whole: true, fault: Some("the store is damaged".to_owned()) },
    }
}

#[test]
fn every_state_of_the_waiting_pages_survives_the_trip_and_says_what_happens_with_them() -> Tested {
    let states = [
        (PagesReading::Idle, "not being read: `sift sync` reads them"),
        (PagesReading::Unset, "no reading model is set"),
        (PagesReading::Next, "read as soon as no sync runs"),
        (PagesReading::Underway { at_work: 1, tokens: 0 }, "being read"),
        (PagesReading::Ended("the model did not start".to_owned()), "the model did not start"),
    ];
    for (reading, said) in states {
        let report = Synced { pages: waiting(reading), ..synced(SyncPhase::Done, None) };
        let printed = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![report.clone()])))?;
        assert_eq!(printed.pointer("/synced/0/pages/state"), Some(&json!(said)));
        assert_eq!(printed.pointer("/synced/0/pages/waiting"), Some(&json!(40)));
        assert_round(&sync_call(), &Reply::Synced(vec![report]))?;
    }
    let none = Synced { pages: PagesWaiting::default(), ..synced(SyncPhase::Done, None) };
    let quiet = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![none.clone()])))?;
    assert_eq!(quiet.pointer("/synced/0/pages"), None);
    assert_round(&sync_call(), &Reply::Synced(vec![none]))
}

fn reading_options(fake: ReaderFake) -> Result<Options, Box<dyn Error>> {
    let mut chosen = options();
    chosen.converter = CONVERT_WORKER.found()?;
    chosen.launcher = Arc::new(started(Arc::new(fake), Arc::default()));
    Ok(chosen)
}

#[test]
fn a_scan_is_read_behind_the_sync_of_a_caller_that_waits_for_its_pages() -> Tested {
    let (rig, fake) = (Rig::new()?, one_by_one());
    let folder = rig.folder("scans", &[("note.md", "amber cedar")])?;
    fs::write(folder.join("a.bmp"), scanned("a.bmp")?)?;
    fake.page("a.bmp", 1, PageLot::Read(whole("The text of the scan")))?;
    let package = packaged(rig.dir.path(), TinyModel::Qwen3)?;
    copy_folder(rig.files.as_ref(), &package)?;
    let mut config = folders(&[("scans", &folder)]);
    config.reader = ModelChoice::Package(package);
    rig.home.write(&config)?;
    let engine = rig.engine_of(reading_options(fake)?, Arc::new(far()))?;
    let door = hosted(rig, engine, DoorWaits::default())?;
    let (code, synced) = door.value("/v1/sync", "{\"wait\": \"pages\"}")?;
    assert_eq!((code, synced.pointer("/synced/0/pages")), (200, None), "{synced}");
    let (_, status) = door.value("/v1/status", "{}")?;
    let read = |key: &str| status.pointer(&format!("/collections/0/pages/{key}")).cloned();
    assert_eq!(
        (read("waiting"), read("read"), read("counted_whole")),
        (Some(json!(0)), Some(json!(1)), Some(json!(true)))
    );
    assert_eq!(at(&status, "/reader"), "ready on cpu");
    Ok(())
}

#[test]
fn a_sync_report_names_the_files_of_passages_without_a_vector_and_omits_both_where_there_is_none() -> Tested {
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![synced(SyncPhase::Done, None)])))?;
    assert_eq!(printed.pointer("/synced/0/numberless"), Some(&json!(10)));
    assert_eq!(printed.pointer("/synced/0/numberless_files/0/path"), Some(&json!("d.md")));
    let sound = Synced { numberless: 0, numberless_files: Vec::new(), ..synced(SyncPhase::Done, None) };
    let quiet = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![sound])))?;
    assert_eq!(quiet.pointer("/synced/0/numberless"), None);
    assert_eq!(quiet.pointer("/synced/0/numberless_files"), None);
    Ok(())
}
