use std::path::PathBuf;
use std::time::Duration;

use sift_engine::call::{Call, Syncing, Wait};
use sift_engine::config::ModelChoice;
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, Reply, SyncPhase, Synced};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::rig::{Rig, Tested, answered, host, listed, places, searching, settled, status, sync};

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];

pub(crate) const UNSET: &str = "meaning: no model is set any more: this sync encodes no further";

struct Waiting {
    engine: Engine,
    served: Serving,
    rig: Rig,
    folder: PathBuf,
}

fn waiting() -> Result<Waiting, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    rig.model()?;
    let paused = Fake::with("m", Manner { pausing_at: Some(0), ..Manner::default() });
    let served = Serving::with("tok", WorkerScript::new(paused))?;
    host(&rig, &served);
    let engine = rig.engine()?;
    Ok(Waiting { engine, served, rig, folder })
}

fn finished(engine: &Engine) -> Result<Synced, Box<dyn std::error::Error>> {
    settled(engine);
    let seen = status(engine)?;
    Ok(seen.collections.first().and_then(|detail| detail.last.clone()).ok_or("a finished round")?)
}

#[test]
fn a_sync_whose_agent_is_still_at_work_indexes_its_words_and_encodes_in_the_same_round() -> Tested {
    let Waiting { engine, served, rig: _rig, .. } = waiting()?;
    let synced = sync(&engine, &[], Wait::Words)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!(
        (one.phase, one.fault.as_deref(), one.added, one.passages, one.encoded),
        (SyncPhase::Meaning, None, 3, 3, 0)
    );
    assert_eq!(listed(&engine)?.first().map(|each| each.syncing), Some(Some(SyncPhase::Meaning)));
    let found = answered(&engine, &searching(&["amber cedar"], &[], 4_000))?;
    assert_eq!(places(&found), ["notes/a.md:1-1"]);
    served.resume();
    let last = finished(&engine)?;
    assert_eq!(
        (last.phase, last.fault.as_deref(), last.added, last.passages, last.encoded),
        (SyncPhase::Done, None, 3, 3, 3)
    );
    Ok(())
}

#[test]
fn a_sync_asked_while_another_runs_is_answered_by_a_fresh_round() -> Tested {
    let Waiting { engine, served, rig: _rig, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    let impatient = Call::Sync(Syncing {
        collections: Vec::new(),
        wait: Wait::Meaning,
        patience: Duration::ZERO,
        left_out: sift_engine::call::LeftOutPassages::Stay,
    });
    let Reply::Synced(early) = engine.call(&impatient)? else { return Err("no sync".into()) };
    assert_eq!(early.first().map(|one| (one.unchanged, one.fault.clone())), Some((0, None)));
    served.resume();
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.added, last.unchanged), (SyncPhase::Done, 0, 3));
    Ok(())
}

#[test]
fn a_sync_asked_while_a_round_waits_for_its_agent_indexes_what_changed_without_that_wait() -> Tested {
    let Waiting { engine, served, rig: _rig, folder } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    std::fs::write(folder.join("d.md"), "nectar orchid pebble quartz")?;
    let again = sync(&engine, &[], Wait::Words)?;
    let one = again.first().ok_or("one sync")?;
    assert_eq!((one.phase, one.added, one.unchanged, one.fault.as_deref()), (SyncPhase::Meaning, 1, 3, None));
    let found = answered(&engine, &searching(&["nectar orchid"], &[], 4_000))?;
    assert_eq!(places(&found), ["notes/d.md:1-1"]);
    served.resume();
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.added, last.unchanged), (SyncPhase::Done, 1, 3));
    Ok(())
}

#[test]
fn unsetting_the_model_ends_a_round_that_waits_for_it_and_says_why() -> Tested {
    let Waiting { engine, served, rig, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    rig.configure(|config| {
        config.model = ModelChoice::Open;
    })?;
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.encoded, last.fault.as_deref()), (SyncPhase::Done, 0, Some(UNSET)));
    assert_eq!(status(&engine)?.model, ModelStatus::Unset);
    served.resume();
    Ok(())
}

#[test]
fn removing_a_collection_ends_its_round_that_waits_for_the_model() -> Tested {
    let Waiting { engine, served, rig, .. } = waiting()?;
    sync(&engine, &[], Wait::Words)?;
    rig.configure(|config| drop(config.collections.remove("notes")))?;
    assert_eq!(status(&engine)?.collections.len(), 0);
    rig.clock.advance(Duration::from_secs(1));
    until(|| engine.idle() == Duration::from_secs(1));
    assert_eq!(engine.idle(), Duration::from_secs(1));
    served.resume();
    Ok(())
}
