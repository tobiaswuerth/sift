use std::sync::Arc;

use sift_engine::call::Wait;
use sift_engine::engine::Engine;
use sift_testkit::encoder::Fake;
use sift_testkit::worker::Serving;

use crate::rig::{Rig, Tested, options, refusing, sync, syncing};

const NOTES: [(&str, &str); 1] = [("a.md", "amber cedar delta ember")];

fn engine_refusing(rig: &Rig, prefix: &'static str) -> Result<Engine, Box<dyn std::error::Error>> {
    let mut refused = options();
    refused.starter = refusing(prefix);
    Ok(Engine::open(rig.home.clone(), refused, Arc::new(crate::rig::Unplugged))?)
}

#[test]
fn an_engine_whose_threads_cannot_be_started_is_not_opened_and_says_so() -> Tested {
    let rig = Rig::new()?;
    let fault = engine_refusing(&rig, "sift-pool").err().ok_or("a fault")?;
    assert!(fault.to_string().contains("the engine's threads could not be started"), "{fault}");
    Ok(())
}

#[test]
fn a_sync_whose_thread_cannot_be_started_fails_and_names_the_sync() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let engine = engine_refusing(&rig, "sift-sync")?;
    let fault = engine.call(&syncing(&[], Wait::Nothing)).err().ok_or("a fault")?;
    assert!(fault.to_string().contains("no thread could be started for the sync"), "{fault}");
    Ok(())
}

#[test]
fn a_model_whose_thread_cannot_be_started_fails_the_meaning_of_a_sync_and_names_the_model() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let front = rig.model()?;
    let served = Serving::with(front, "tok", Fake::new("m"))?;
    rig.serve(&format!("tok@{}", served.address))?;
    let engine = engine_refusing(&rig, "sift-model-start")?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let fault = synced.first().and_then(|one| one.fault.clone()).ok_or("a fault")?;
    assert!(fault.contains("no thread could be started for the model"), "{fault}");
    Ok(())
}

#[test]
fn an_engine_shows_the_home_it_was_opened_on() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    assert_eq!(engine.home().folder, rig.home.folder);
    Ok(())
}
