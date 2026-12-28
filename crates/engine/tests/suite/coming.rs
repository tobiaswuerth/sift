use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_engine::call::{Call, Wait};
use sift_engine::engine::{Engine, Options};
use sift_engine::reply::{HostedState, ModelStatus, Models, Reply, SyncPhase};
use sift_proto::asks::EngineAsk;
use sift_testkit::clock::until;
use sift_testkit::encoder::Fake;
use sift_testkit::worker::Serving;

use crate::meaning::{Meant, meant};
use crate::rig::{Tested, Unplugged, answered, host, options, searching, settled, status, sync, unhost};
use crate::toldagent::{FETCHING, FILES_REASON, ToldAgent, awaiting_room};

fn encoded_before(kit: &Meant) -> Result<ContentHash, Box<dyn std::error::Error>> {
    let served = Serving::start("tok", Fake::new("m"))?;
    host(&kit.rig, &served);
    let engine = kit.rig.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    drop(engine);
    unhost(&kit.rig);
    let folder = kit.rig.home.read()?.model.package().cloned().ok_or("a model was set")?;
    let name = folder.file_name().and_then(|name| name.to_str()).ok_or("a named package")?;
    Ok(ContentHash::parsed(name).ok_or("a hash for a name")?)
}

const NO_ROOM: &str = "GPU 0 could not load it: out of memory";

#[test]
fn a_model_that_waits_for_room_is_told_so_with_the_reason_and_a_load_ends_at_its_patience() -> Tested {
    let kit = meant()?;
    let package = encoded_before(&kit)?;
    let agent = ToldAgent::default();
    agent.tell(awaiting_room(package, NO_ROOM));
    let chosen = Options { agent: agent.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let waiting = ModelStatus::Waiting(NO_ROOM.to_owned());
    let seen = status(&engine)?;
    let shown = seen.agents.first().ok_or("the own agent")?;
    let unplaced: Vec<(&str, HostedState)> = shown.unplaced.iter().map(|one| (one.why.as_str(), one.state)).collect();
    assert_eq!((seen.model.clone(), unplaced), (waiting.clone(), vec![(NO_ROOM, HostedState::Out)]));
    let loaded = engine.call(&Call::Load(Duration::ZERO))?;
    assert_eq!(loaded, Reply::Loaded(Models { model: waiting, ranker: ModelStatus::Unset }));
    Ok(())
}

fn statuses_asked(agent: &ToldAgent) -> usize {
    agent.heard().iter().filter(|ask| matches!(ask, EngineAsk::Status)).count()
}

#[test]
fn while_the_files_of_a_model_are_fetched_work_waits_and_a_search_says_why_and_all_goes_through_after() -> Tested {
    let kit = meant()?;
    let package = encoded_before(&kit)?;
    let agent = ToldAgent::default();
    agent.fetching(package);
    let chosen = Options { agent: agent.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home.clone(), chosen, Arc::new(Unplugged))?;
    let coming = status(&engine)?;
    assert_eq!(coming.model, ModelStatus::Loading);
    let shown = coming.agents.first().ok_or("the own agent")?;
    let unplaced: Vec<(&str, HostedState)> = shown.unplaced.iter().map(|one| (one.why.as_str(), one.state)).collect();
    assert_eq!((unplaced, shown.devices.len()), (vec![(FILES_REASON, HostedState::Loading)], 0));
    kit.rig.folder("notes", &[("d.md", "nectar orchid pebble quartz")])?;
    let queued = sync(&engine, &[], Wait::Words)?;
    assert_eq!(queued.first().map(|one| (one.phase, one.added, one.encoded)), Some((SyncPhase::Meaning, 1, 0)));
    until(|| agent.heard().iter().any(|ask| matches!(ask, EngineAsk::Call(call) if !call.head.search)));
    let found = answered(&engine, &searching(&["nectar orchid"], &[], 4_000))?;
    assert_eq!(found.hits.first().map(|hit| hit.at.as_str()), Some("notes/d.md:1-1"));
    let note = found.partial.ok_or("a note")?;
    assert!(note.contains(FETCHING), "{note}");
    let loaded = std::thread::scope(|scope| {
        let before = statuses_asked(&agent);
        let waiting = scope.spawn(|| engine.call(&Call::Load(Duration::from_secs(1))));
        until(|| statuses_asked(&agent) > before);
        kit.rig.clock.advance(Duration::from_secs(5));
        let after = statuses_asked(&agent);
        until(|| statuses_asked(&agent) >= after.saturating_add(3));
        agent.files_are_here();
        waiting.join().ok()
    });
    let ready = ModelStatus::Ready { device: "the processor".to_owned(), note: None };
    assert_eq!(loaded, Some(Ok(Reply::Loaded(Models { model: ready.clone(), ranker: ModelStatus::Unset }))));
    settled(&engine);
    let seen = status(&engine)?;
    let last = seen.collections.first().and_then(|one| one.last.clone()).ok_or("a finished sync")?;
    assert_eq!((last.phase, last.fault.clone(), last.encoded), (SyncPhase::Done, None, 1));
    assert_eq!(seen.model, ready);
    assert_eq!(answered(&engine, &searching(&["nectar orchid"], &[], 4_000))?.partial, None);
    Ok(())
}
