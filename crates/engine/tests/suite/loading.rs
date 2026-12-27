use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_engine::call::{Call, Syncing, Wait};
use sift_engine::config::ModelChoice;
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::reply::{ModelStatus, Reply, SyncPhase, Synced};
use sift_testkit::clock::until;
use sift_testkit::encoder::Fake;
use sift_testkit::worker::Serving;

use crate::rig::{Rig, Tested, answered, listed, places, searching, settled, status, sync};

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];

pub(crate) const UNSET: &str = "meaning: no model is set any more: this sync encodes no further";

struct Waiting {
    _rig: Rig,
    engine: Engine,
    silent: TcpListener,
    front: ContentHash,
    folder: PathBuf,
}

fn waiting() -> Result<Waiting, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let front = rig.model()?;
    let silent = TcpListener::bind("127.0.0.1:0")?;
    rig.serve(&format!("tok@{}", silent.local_addr()?))?;
    let engine = rig.engine()?;
    Ok(Waiting { _rig: rig, engine, silent, front, folder })
}

fn finished(engine: &Engine) -> Result<Synced, Box<dyn std::error::Error>> {
    settled(engine);
    let seen = status(engine)?;
    Ok(seen.collections.first().and_then(|detail| detail.last.clone()).ok_or("a finished round")?)
}

#[test]
fn a_sync_on_a_worker_that_is_not_ready_indexes_its_words_and_its_phase_says_what_runs() -> Tested {
    let Waiting { _rig, engine, silent, .. } = waiting()?;
    let synced = sync(&engine, &[], Wait::Words)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!(
        (one.phase, one.fault.as_deref(), one.added, one.passages, one.encoded),
        (SyncPhase::Meaning, None, 3, 3, 0)
    );
    assert_eq!(status(&engine)?.model, ModelStatus::Loading);
    assert_eq!(listed(&engine)?.first().map(|each| each.syncing), Some(Some(SyncPhase::Meaning)));
    let found = answered(&engine, &searching(&["amber cedar"], &[], 4_000))?;
    assert_eq!(places(&found), ["notes/a.md:1-1"]);
    let dialled = silent.accept()?;
    drop(dialled);
    drop(silent);
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.added, last.encoded), (SyncPhase::Done, 3, 0));
    let seen = status(&engine)?.model;
    let ModelStatus::Failed(failed) = seen else { return Err(format!("{seen:?}").into()) };
    assert!(failed.starts_with("the model did not start: "), "{failed}");
    assert_eq!(last.fault, Some(format!("meaning: {failed}")));
    Ok(())
}

#[test]
fn the_same_sync_encodes_once_its_worker_is_ready_without_a_second_round() -> Tested {
    let Waiting { _rig, engine, silent, front, .. } = waiting()?;
    let synced = sync(&engine, &[], Wait::Words)?;
    assert_eq!(synced.first().map(|one| (one.phase, one.encoded)), Some((SyncPhase::Meaning, 0)));
    let _served = Serving::on(silent, front, "tok", Fake::new("m"))?;
    let last = finished(&engine)?;
    assert_eq!(
        (last.phase, last.fault.as_deref(), last.added, last.passages, last.encoded),
        (SyncPhase::Done, None, 3, 3, 3)
    );
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    Ok(())
}

#[test]
fn a_stop_ends_a_wait_for_the_models_and_says_that_the_engine_was_stopped() -> Tested {
    let Waiting { _rig, engine, silent, .. } = waiting()?;
    let ended = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| engine.call(&Call::Load(Duration::from_secs(600))));
        until(|| status(&engine).is_ok_and(|seen| seen.model == ModelStatus::Loading));
        let stopping = engine.call(&Call::Stop);
        (stopping, waiting.join().ok())
    });
    let said = "the engine was stopped while it started the models: run `sift setup` again to see that they run";
    assert_eq!(ended, (Ok(Reply::Stopping), Some(Err(Fault::Failed(said.to_owned())))));
    drop(silent);
    Ok(())
}

#[test]
fn a_sync_asked_while_another_runs_is_answered_by_a_fresh_round() -> Tested {
    let Waiting { _rig, engine, silent, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    let impatient = Call::Sync(Syncing { collections: Vec::new(), wait: Wait::Meaning, patience: Duration::ZERO });
    let Reply::Synced(early) = engine.call(&impatient)? else { return Err("no sync".into()) };
    assert_eq!(early.first().map(|one| (one.unchanged, one.fault.clone())), Some((0, None)));
    drop(silent);
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.added, last.unchanged), (SyncPhase::Done, 0, 3));
    Ok(())
}

#[test]
fn a_sync_asked_while_a_round_waits_for_its_model_indexes_what_changed_without_that_wait() -> Tested {
    let Waiting { _rig, engine, silent, folder, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    std::fs::write(folder.join("d.md"), "nectar orchid pebble quartz")?;
    let again = sync(&engine, &[], Wait::Words)?;
    let one = again.first().ok_or("one sync")?;
    assert_eq!((one.phase, one.added, one.unchanged, one.fault.as_deref()), (SyncPhase::Meaning, 1, 3, None));
    let found = answered(&engine, &searching(&["nectar orchid"], &[], 4_000))?;
    assert_eq!(places(&found), ["notes/d.md:1-1"]);
    drop(silent);
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.added, last.unchanged), (SyncPhase::Done, 1, 3));
    Ok(())
}

#[test]
fn a_round_asked_for_after_the_model_was_changed_runs_with_the_model_set_then() -> Tested {
    let Waiting { _rig: rig, engine, silent, front, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    let served = Serving::start(front, "tok", "m")?;
    rig.serve(&format!("tok@{}", served.address))?;
    let again = sync(&engine, &[], Wait::Meaning)?;
    let one = again.first().ok_or("one sync")?;
    assert_eq!((one.phase, one.fault.as_deref(), one.unchanged, one.encoded), (SyncPhase::Done, None, 3, 3));
    drop(silent);
    Ok(())
}

#[test]
fn a_sync_tries_a_model_that_failed_at_once_and_its_fault_says_when_sift_tries_by_itself() -> Tested {
    let Waiting { _rig, engine, silent, front, .. } = waiting()?;
    let address = silent.local_addr()?;
    sync(&engine, &[], Wait::Words)?;
    drop(silent);
    let failed = finished(&engine)?.fault.unwrap_or_default();
    assert!(failed.starts_with("meaning: the model did not start: "), "{failed}");
    assert!(failed.ends_with("; sift tries again in 30 s, or at once with `sift sync`"), "{failed}");
    let _served = Serving::on(TcpListener::bind(address)?, front, "tok", Fake::new("m"))?;
    let again = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(again.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    Ok(())
}

#[test]
fn unsetting_the_model_ends_a_round_that_waits_for_it_and_says_why() -> Tested {
    let Waiting { _rig: rig, engine, silent, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    rig.configure(|config| {
        config.model = ModelChoice::Open;
        (config.worker, config.worker_certificate) = (None, None);
    })?;
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.encoded, last.fault.as_deref()), (SyncPhase::Done, 0, Some(UNSET)));
    assert_eq!(status(&engine)?.model, ModelStatus::Unset);
    drop(silent);
    Ok(())
}

#[test]
fn removing_a_collection_ends_its_round_that_waits_for_the_model() -> Tested {
    let Waiting { _rig: rig, engine, silent, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    rig.configure(|config| drop(config.collections.remove("notes")))?;
    assert_eq!(status(&engine)?.collections.len(), 0);
    rig.clock.advance(Duration::from_secs(1));
    until(|| engine.idle() == Duration::from_secs(1));
    assert_eq!(engine.idle(), Duration::from_secs(1));
    drop(silent);
    Ok(())
}

#[test]
fn a_round_that_waits_goes_on_with_the_model_that_was_set_meanwhile() -> Tested {
    let Waiting { _rig: rig, engine, silent, front, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    let served = Serving::start(front, "tok", "m")?;
    rig.serve(&format!("tok@{}", served.address))?;
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.fault.as_deref(), last.encoded), (SyncPhase::Done, None, 3));
    drop(silent);
    Ok(())
}
