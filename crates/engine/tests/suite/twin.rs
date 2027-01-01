use std::net::TcpListener;
use std::sync::{Arc, Barrier};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_engine::call::Call;
use sift_engine::config::ModelChoice;
use sift_engine::engine::{Engine, Options};
use sift_engine::reply::{ModelStatus, Models, Reply, SyncPhase};
use sift_proto::agent::{HostingStands, HostingTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerOrder};
use sift_testkit::clock::until;
use sift_testkit::encoder::Fake;
use sift_testkit::worker::Serving;

use crate::meaning::{Meant, meant};
use crate::rig::{
    Gate, Rig, Tested, Unplugged, Wait, answered, host, options, refusing, searching, served_by, settled, status, sync,
    syncing,
};
use crate::toldagent::ToldAgent;

pub(crate) const OWN_WHY: &str = "this machine has no memory for the model";
pub(crate) const FAR_WHY: &str = "that machine has no driver for the model";

pub(crate) fn telling_out(package: ContentHash, why: &str) -> MachineState {
    let out = HostingTold { package, card: None, stands: HostingStands::Out, size: 0, bytes: 0, why: why.to_owned() };
    MachineState { devices: Vec::new(), hostings: vec![out] }
}

pub(crate) fn unable_own(package: ContentHash) -> ToldAgent {
    let agent = ToldAgent::default();
    agent.tell(telling_out(package, OWN_WHY));
    agent.unable(OWN_WHY);
    agent
}

struct Twin {
    engine: Engine,
    served: Serving,
    own: ToldAgent,
    kit: Meant,
}

pub(crate) fn package_of(rig: &Rig) -> Result<ContentHash, Box<dyn std::error::Error>> {
    let folder = rig.home.read()?.model.package().cloned();
    let folder = folder.ok_or("a model was set")?;
    let name = folder.file_name().and_then(|name| name.to_str()).ok_or("a named package")?;
    Ok(ContentHash::parsed(name).ok_or("a hash for a name")?)
}

fn twin() -> Result<Twin, Box<dyn std::error::Error>> {
    let kit = meant()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    served_by(&kit.rig, &served)?;
    let own = unable_own(package_of(&kit.rig)?);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home.clone(), chosen, Arc::new(Unplugged))?;
    Ok(Twin { engine, served, own, kit })
}

fn loads(served: &Serving) -> Vec<ModelKind> {
    let kind = |order| if let WorkerOrder::Load(load) = order { Some(load.kind) } else { None };
    served.orders().into_iter().filter_map(kind).collect()
}

#[test]
fn a_sync_runs_through_the_other_agent_where_the_own_one_cannot_load_the_model() -> Tested {
    let Twin { own: _own, kit: _kit, served: _served, engine } = twin()?;
    status(&engine)?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.phase, one.fault.clone(), one.encoded), (SyncPhase::Done, None, 3));
    Ok(())
}

#[test]
fn a_search_takes_its_meaning_from_the_other_agent_where_the_own_one_cannot_load_the_model() -> Tested {
    let kit = meant()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    let package = package_of(&kit.rig)?;
    host(&kit.rig, &served);
    let encoding = kit.rig.engine()?;
    sync(&encoding, &[], Wait::Meaning)?;
    settled(&encoding);
    drop(encoding);
    served_by(&kit.rig, &served)?;
    let own = unable_own(package);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let loaded = engine.call(&Call::Load(Duration::from_secs(600)))?;
    assert!(matches!(&loaded, Reply::Loaded(Models { model: ModelStatus::Ready { .. }, .. })), "{loaded:?}");
    let before = served.asked().iter().filter(|head| head.search).count();
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(found.partial, None);
    let after = served.asked().iter().filter(|head| head.search).count();
    assert_eq!(after, before.saturating_add(1));
    Ok(())
}

#[test]
fn a_load_reaches_the_other_agent_though_it_is_joined_after_the_seek_and_the_model_is_ready() -> Tested {
    let Twin { own: _own, kit: _kit, served, engine } = twin()?;
    let loaded = engine.call(&Call::Load(Duration::from_secs(600)))?;
    let note = Some("a search asks for it".to_owned());
    let ready = ModelStatus::Ready { device: format!("the processor at {}", served.address), note };
    assert_eq!(loaded, Reply::Loaded(Models { model: ready, ranker: ModelStatus::Unset }));
    assert_eq!(loads(&served), [ModelKind::Embedding]);
    Ok(())
}

#[test]
fn a_status_tells_the_best_that_any_agent_tells_and_the_own_reason_only_beside_it() -> Tested {
    let kit = meant()?;
    let package = package_of(&kit.rig)?;
    let far = ToldAgent::default();
    let hosted = HostingTold { package, card: None, stands: HostingStands::In, size: 7, bytes: 9, why: String::new() };
    far.tell(MachineState { devices: Vec::new(), hostings: vec![hosted] });
    let address = far.listening()?;
    kit.rig.serve(&format!("tok@{address}"))?;
    let own = unable_own(package);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let seen = status(&engine)?;
    assert_eq!(seen.model, ModelStatus::Ready { device: format!("the processor at {address}"), note: None });
    let reasons: Vec<Vec<String>> =
        seen.agents.iter().map(|each| each.unplaced.iter().map(|model| model.why.clone()).collect()).collect();
    assert_eq!(reasons, [vec![OWN_WHY.to_owned()], Vec::new()]);
    Ok(())
}

#[test]
fn a_model_that_is_ready_on_both_agents_is_told_as_ready_on_the_own_one_whose_name_is_left_out() -> Tested {
    let kit = meant()?;
    let package = package_of(&kit.rig)?;
    let holding = |card| {
        let agent = ToldAgent::default();
        let hosted = HostingTold { package, card, stands: HostingStands::In, size: 7, bytes: 9, why: String::new() };
        agent.tell(MachineState { devices: Vec::new(), hostings: vec![hosted] });
        agent
    };
    let (own, far) = (holding(Some(1)), holding(None));
    kit.rig.serve(&format!("tok@{}", far.listening()?))?;
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "GPU 1".to_owned(), note: None });
    Ok(())
}

#[test]
fn where_neither_agent_can_load_the_model_a_sync_ends_unready_with_both_reasons_and_a_load_at_once() -> Tested {
    let kit = meant()?;
    let package = package_of(&kit.rig)?;
    let far = ToldAgent::default();
    far.tell(telling_out(package, FAR_WHY));
    far.unable(FAR_WHY);
    let address = far.listening()?;
    kit.rig.serve(&format!("tok@{address}"))?;
    let own = unable_own(package);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    status(&engine)?;
    let loaded = engine.call(&Call::Load(Duration::from_secs(600)))?;
    let both = format!("this machine: {OWN_WHY}; {address}: {FAR_WHY}");
    let failed = ModelStatus::Failed(both);
    assert_eq!(loaded, Reply::Loaded(Models { model: failed, ranker: ModelStatus::Unset }));
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.phase, one.encoded), (SyncPhase::Done, 0));
    assert_eq!(one.fault, Some(format!("meaning: this machine: {OWN_WHY}; {address}: {FAR_WHY}")));
    Ok(())
}

#[test]
fn a_model_that_an_agent_tells_as_out_with_a_reason_has_failed_and_a_load_does_not_wait_for_it() -> Tested {
    let kit = meant()?;
    let own = unable_own(package_of(&kit.rig)?);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let loaded = engine.call(&Call::Load(Duration::from_secs(600)))?;
    let failed = ModelStatus::Failed(OWN_WHY.to_owned());
    assert_eq!(loaded, Reply::Loaded(Models { model: failed.clone(), ranker: ModelStatus::Unset }));
    assert_eq!(status(&engine)?.model, failed);
    Ok(())
}

fn works(agent: &ToldAgent) -> Vec<bool> {
    let told = |ask| if let EngineAsk::Works { busy } = ask { Some(busy) } else { None };
    agent.heard().into_iter().filter_map(told).collect()
}

#[test]
fn a_rest_beside_a_sync_never_tells_the_agents_that_the_engine_rests_while_its_job_runs() -> Tested {
    let kit = meant()?;
    let gate = Gate::closed();
    let own = ToldAgent::default();
    own.hold_calls(&gate);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let started = Barrier::new(2);
    let synced = std::thread::scope(|scope| {
        let resting = scope.spawn(|| {
            started.wait();
            engine.rest();
        });
        started.wait();
        let synced = engine.call(&syncing(&[], Wait::Nothing));
        (synced.map(drop), resting.join().ok())
    });
    assert_eq!(synced, (Ok(()), Some(())));
    engine.rest();
    status(&engine)?;
    assert_eq!(works(&own), [true]);
    gate.open();
    settled(&engine);
    Ok(())
}

#[test]
fn a_sync_whose_later_job_cannot_start_still_tells_the_agents_that_the_engine_works() -> Tested {
    let kit = meant()?;
    kit.rig.add("tides", &kit.rig.folder("tides", &[("harbor.md", "the tide log")])?)?;
    let gate = Gate::closed();
    let own = ToldAgent::default();
    own.hold_calls(&gate);
    let mut chosen = Options { agent: own.own(), ..options(&kit.rig) };
    chosen.starter = refusing("sift-sync-tides");
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let fault = engine.call(&syncing(&[], Wait::Nothing)).err().ok_or("a fault")?;
    assert!(fault.to_string().contains("no thread could be started for the sync"), "{fault}");
    status(&engine)?;
    assert_eq!(works(&own), [true]);
    gate.open();
    settled(&engine);
    Ok(())
}

fn assert_served_at(address: &str, engine: &Engine, encoded: u64) -> Tested {
    let synced = sync(engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.phase, one.fault.clone(), one.encoded), (SyncPhase::Done, None, encoded));
    assert_eq!(answered(engine, &searching(&["amber"], &[], 4_000))?.partial, None);
    let loaded = engine.call(&Call::Load(Duration::from_secs(600)))?;
    assert!(matches!(&loaded, Reply::Loaded(Models { model: ModelStatus::Ready { .. }, .. })), "{loaded:?}");
    let seen = status(engine)?.model;
    let ModelStatus::Ready { device, .. } = seen else { return Err(format!("not ready: {seen:?}").into()) };
    assert_eq!(device, format!("the processor at {address}"));
    Ok(())
}

#[test]
fn with_an_own_agent_that_cannot_run_the_model_the_named_one_serves_from_the_first_call_until_it_is_gone() -> Tested {
    let kit = meant()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    let address = served.address.clone();
    kit.rig.serve(&format!("tok@{address}"))?;
    let own = unable_own(package_of(&kit.rig)?);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home.clone(), chosen, Arc::new(Unplugged))?;
    assert_served_at(&address, &engine, 3)?;
    kit.rig.clock.advance(Duration::from_secs(30));
    kit.rig.folder("notes", &[("d.md", "nectar orchid pebble quartz")])?;
    assert_served_at(&address, &engine, 1)?;
    drop(served);
    kit.rig.clock.advance(Duration::from_secs(30));
    kit.rig.folder("notes", &[("e.md", "quartz ridge")])?;
    status(&engine)?;
    let synced = sync(&engine, &[], Wait::Words)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.phase, one.fault.clone()), (SyncPhase::Meaning, None));
    let note = one.note.clone().ok_or("what the sync waits for")?;
    assert!(note.starts_with(&format!("the agent at {address} does not answer")) && note.contains(OWN_WHY), "{note}");
    kit.rig.configure(|config| config.model = ModelChoice::Open)?;
    settled(&engine);
    Ok(())
}

fn assert_first_search_answered_by_the_named(own_unable: fn(&ToldAgent)) -> Tested {
    let kit = meant()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    host(&kit.rig, &served);
    let encoding = kit.rig.engine()?;
    sync(&encoding, &[], Wait::Meaning)?;
    settled(&encoding);
    drop(encoding);
    served_by(&kit.rig, &served)?;
    let own = ToldAgent::default();
    let package = package_of(&kit.rig)?;
    own.tell(telling_out(package, OWN_WHY));
    own_unable(&own);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(found.partial, None);
    assert_eq!(served.asked().iter().filter(|head| head.search).count(), 1);
    Ok(())
}

#[test]
fn the_first_search_of_a_fresh_engine_gets_its_meaning_from_the_named_agent_where_the_own_one_is_known_unable() -> Tested
{
    assert_first_search_answered_by_the_named(|own| own.unable(OWN_WHY))
}

#[test]
fn a_search_that_an_agent_answers_as_unable_is_asked_again_of_the_other_within_the_same_search() -> Tested {
    assert_first_search_answered_by_the_named(|own| own.unable_once_asked(OWN_WHY))
}

pub(crate) fn silent() -> std::io::Result<(String, JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    Ok((address, std::thread::spawn(move || drop(listener.accept()))))
}

#[test]
fn an_agent_that_lists_nothing_for_the_model_can_run_it_and_a_load_waits_for_it() -> Tested {
    let kit = meant()?;
    let package = package_of(&kit.rig)?;
    let far = ToldAgent::default();
    let address = far.listening()?;
    kit.rig.serve(&format!("tok@{address}"))?;
    let own = unable_own(package);
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    assert_eq!(status(&engine)?.model, ModelStatus::Unloaded);
    let statuses = || far.heard().iter().filter(|ask| matches!(ask, EngineAsk::Status)).count();
    let loaded = std::thread::scope(|scope| {
        let before = statuses();
        let waiting = scope.spawn(|| engine.call(&Call::Load(Duration::from_secs(600))));
        until(|| statuses() >= before.saturating_add(3));
        let hosted =
            HostingTold { package, card: None, stands: HostingStands::In, size: 7, bytes: 9, why: String::new() };
        far.tell(MachineState { devices: Vec::new(), hostings: vec![hosted] });
        waiting.join().ok()
    });
    let ready = ModelStatus::Ready { device: format!("the processor at {address}"), note: None };
    assert_eq!(loaded, Some(Ok(Reply::Loaded(Models { model: ready, ranker: ModelStatus::Unset }))));
    Ok(())
}
