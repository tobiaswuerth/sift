use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use sift_engine::call::Wait;
use sift_engine::config::{Config, ModelChoice};
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, SyncPhase, Synced};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::tiny::{TinyModel, packaged};
use sift_testkit::worker::Serving;

use crate::loading::UNSET;
use crate::rig::{Rig, Tested, answered, listed, places, searching, served_by, settled, status, sync};

pub(crate) const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];
const REPLACED: &str = "meaning: another model was set: sync again to encode with it";
const MOVED: &str = "meaning: the settings name another agent or reach it in another way: sync again to encode with it";
const BESIDE: &str = "meaning: another of the models in the settings was changed: sync again to encode what is left";

struct Held {
    rig: Rig,
    engine: Engine,
    served: Serving,
    folder: PathBuf,
}

fn held() -> Result<Held, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    rig.model()?;
    let paused = Fake::with("m", Manner { pausing_at: Some(0), ..Manner::default() });
    let served = Serving::with("tok", WorkerScript::new(paused))?;
    served_by(&rig, &served)?;
    let engine = rig.engine()?;
    let first = sync(&engine, &[], Wait::Words)?;
    assert_eq!(first.first().map(|one| (one.phase, one.added)), Some((SyncPhase::Meaning, 3)));
    until(|| !served.asked().is_empty());
    Ok(Held { rig, engine, served, folder })
}

pub(crate) fn finished(engine: &Engine) -> Result<Synced, Box<dyn std::error::Error>> {
    settled(engine);
    let seen = status(engine)?;
    Ok(seen.collections.first().and_then(|detail| detail.last.clone()).ok_or("a finished round")?)
}

#[test]
fn a_sync_asked_while_a_round_encodes_ends_that_round_and_indexes_what_changed_first() -> Tested {
    let Held { rig: _rig, engine, served, folder } = held()?;
    fs::write(folder.join("d.md"), "nectar orchid pebble quartz")?;
    let again = sync(&engine, &[], Wait::Words)?;
    assert_eq!(again.first().map(|one| (one.added, one.unchanged)), Some((1, 3)));
    let found = answered(&engine, &searching(&["nectar orchid"], &[], 4_000))?;
    assert_eq!(places(&found), ["notes/d.md:1-1"]);
    served.resume();
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.fault.as_deref(), last.encoded), (SyncPhase::Done, None, 4));
    assert_eq!(listed(&engine)?.first().map(|each| (each.passages, each.encoded)), Some((4, 4)));
    Ok(())
}

#[test]
fn unsetting_the_model_ends_a_round_that_encodes_and_says_why() -> Tested {
    let Held { rig, engine, served, .. } = held()?;
    rig.configure(|config| {
        config.model = ModelChoice::Open;
        (config.agent, config.agent_certificate) = (None, None);
    })?;
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.encoded, last.fault.as_deref()), (SyncPhase::Done, 0, Some(UNSET)));
    assert_eq!(status(&engine)?.model, ModelStatus::Unset);
    served.resume();
    Ok(())
}

#[test]
fn another_agent_set_while_a_round_encodes_ends_that_round_and_says_to_sync_again() -> Tested {
    let Held { rig, engine, served, .. } = held()?;
    let other = Serving::start("tok", Fake::new("m"))?;
    served_by(&rig, &other)?;
    let last = finished(&engine)?;
    assert_eq!((last.phase, last.encoded, last.fault.as_deref()), (SyncPhase::Done, 0, Some(MOVED)));
    let again = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(again.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    served.resume();
    Ok(())
}

#[test]
fn a_change_of_a_model_while_a_round_encodes_says_whether_it_was_the_one_that_encodes() -> Tested {
    type Change = fn(&mut Config, PathBuf);
    let changes: [(Change, &str); 2] = [
        (|config, folder| config.model = ModelChoice::Package(folder), REPLACED),
        (|config, folder| config.reader = ModelChoice::Package(folder), BESIDE),
    ];
    for (change, said) in changes {
        let Held { rig, engine, served, .. } = held()?;
        let another = packaged(&rig.dir.path().join("another"), TinyModel::Qwen3)?;
        rig.configure(|config| change(config, another))?;
        let last = finished(&engine)?;
        assert_eq!((last.phase, last.fault.as_deref()), (SyncPhase::Done, Some(said)));
        served.resume();
    }
    Ok(())
}

#[test]
fn removing_a_collection_ends_its_round_that_encodes() -> Tested {
    let Held { rig, engine, served, .. } = held()?;
    rig.configure(|config| drop(config.collections.remove("notes")))?;
    assert_eq!(status(&engine)?.collections.len(), 0);
    rig.clock.advance(Duration::from_secs(1));
    until(|| engine.idle() == Duration::from_secs(1));
    assert_eq!(engine.idle(), Duration::from_secs(1));
    served.resume();
    Ok(())
}
