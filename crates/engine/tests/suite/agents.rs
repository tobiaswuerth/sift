use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_encode::WorkerFault;
use sift_engine::call::{Call, Wait};
use sift_engine::engine::{Engine, Options};
use sift_engine::fault::Fault;
use sift_engine::reply::{
    AgentStatus, DeviceMemory, DeviceStatus, HostedState, ModelHosted, ModelStatus, Models, Reply,
};
use sift_proto::agent::{DeviceFacts, HostingStands, HostingTold, MachineState};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::ModelKind;
use sift_testkit::clock::until;
use sift_testkit::encoder::Fake;
use sift_testkit::worker::Serving;

use crate::rig::{
    Gate, NO_OWN_AGENT, Rig, Tested, Unplugged, answered, host, options, searching, served_by, settled, status, sync,
    unhost,
};
use crate::scans::{Scans, only, waits};
use crate::toldagent::ToldAgent;

const GIB: u64 = 1 << 30;

fn modelled_rig(agent: &ToldAgent) -> Result<(Rig, ContentHash, Engine), Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let package = rig.model()?;
    let chosen = Options { agent: agent.own(), ..options(&rig) };
    let engine = Engine::open(rig.home.clone(), chosen, Arc::new(Unplugged))?;
    Ok((rig, package, engine))
}

fn processor() -> DeviceFacts {
    DeviceFacts { card: None, name: "a processor".to_owned(), total: 16 * GIB, free: Some(8 * GIB) }
}

fn card() -> DeviceFacts {
    DeviceFacts { card: Some(1), name: "a card".to_owned(), total: 24 * GIB, free: Some(6 * GIB) }
}

fn hosting(package: ContentHash, card: Option<u32>, stands: HostingStands, why: &str) -> HostingTold {
    HostingTold { package, card, stands, size: 7, bytes: GIB, why: why.to_owned() }
}

pub(crate) fn told_model(agent: &ToldAgent, package: ContentHash, card: Option<u32>, stands: HostingStands, why: &str) {
    let hostings = vec![hosting(package, card, stands, why)];
    agent.tell(MachineState { devices: vec![processor(), self::card()], hostings });
}

#[test]
fn a_status_shows_each_device_of_the_agent_with_its_memory_and_the_models_it_holds() -> Tested {
    let agent = ToldAgent::default();
    let (_rig, package, engine) = modelled_rig(&agent)?;
    let other = ContentHash::of(b"a model that waits");
    let hostings = vec![
        hosting(package, Some(1), HostingStands::In, ""),
        hosting(other, None, HostingStands::Out, "no memory is free"),
    ];
    agent.tell(MachineState { devices: vec![processor(), card()], hostings });
    let held = |hosted: ContentHash, state, why: &str| ModelHosted {
        package: hosted.to_string(),
        state,
        rows: 7,
        bytes: GIB,
        why: why.to_owned(),
    };
    let devices = vec![
        DeviceStatus {
            device: "the processor".to_owned(),
            name: "a processor".to_owned(),
            memory: None,
            models: Vec::new(),
        },
        DeviceStatus {
            device: "GPU 1".to_owned(),
            name: "a card".to_owned(),
            memory: Some(DeviceMemory { total: 24 * GIB, free: Some(6 * GIB) }),
            models: vec![held(package, HostedState::Loaded, "")],
        },
    ];
    let unplaced = vec![held(other, HostedState::Out, "no memory is free")];
    let shown = AgentStatus {
        agent: "this machine".to_owned(),
        fault: None,
        refused: false,
        put_off: false,
        devices,
        unplaced,
    };
    let seen = status(&engine)?;
    assert_eq!(seen.agents, [shown]);
    assert_eq!(seen.model, ModelStatus::Ready { device: "GPU 1".to_owned(), note: None });
    Ok(())
}

#[test]
fn a_model_is_shown_as_the_agent_says_it_stands() -> Tested {
    let agent = ToldAgent::default();
    let (_rig, package, engine) = modelled_rig(&agent)?;
    assert_eq!(status(&engine)?.model, ModelStatus::Unloaded);
    let ready =
        |note: Option<&str>| ModelStatus::Ready { device: "the processor".to_owned(), note: note.map(str::to_owned) };
    let cases = [
        (HostingStands::Loading, "", ModelStatus::Loading),
        (HostingStands::In, "", ready(None)),
        (
            HostingStands::In,
            "set to a card, runs on the processor",
            ready(Some("set to a card, runs on the processor")),
        ),
        (HostingStands::Leaving, "", ModelStatus::Unloaded),
        (HostingStands::Out, "it does not fit", ModelStatus::Failed("it does not fit".to_owned())),
        (HostingStands::Out, "", ModelStatus::Unloaded),
    ];
    for (stands, why, shown) in cases {
        told_model(&agent, package, None, stands, why);
        assert_eq!(status(&engine)?.model, shown, "{stands:?} {why}");
    }
    Ok(())
}

#[test]
fn a_status_names_the_agent_of_this_machine_and_the_one_the_settings_name() -> Tested {
    let rig = Rig::new()?;
    rig.model()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    served_by(&rig, &served)?;
    let agent = ToldAgent::default();
    let chosen = Options { agent: agent.own(), ..options(&rig) };
    let engine = Engine::open(rig.home, chosen, Arc::new(Unplugged))?;
    let names: Vec<(String, Option<String>)> =
        status(&engine)?.agents.into_iter().map(|each| (each.agent, each.fault)).collect();
    assert_eq!(names, [("this machine".to_owned(), None), (served.address.clone(), None)]);
    Ok(())
}

#[test]
fn an_agent_that_cannot_be_reached_is_shown_with_the_reason_and_a_search_says_meaning_was_left_out() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("a.md", "amber cedar")])?;
    rig.add("notes", &folder)?;
    rig.model()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    host(&rig, &served);
    let encoding = rig.engine()?;
    sync(&encoding, &[], Wait::Meaning)?;
    settled(&encoding);
    drop(encoding);
    unhost(&rig);
    let engine = rig.engine()?;
    let seen = status(&engine)?;
    let unreached = AgentStatus {
        agent: "this machine".to_owned(),
        fault: Some(NO_OWN_AGENT.to_owned()),
        refused: false,
        put_off: false,
        devices: Vec::new(),
        unplaced: Vec::new(),
    };
    assert_eq!(seen.agents, [unreached]);
    assert_eq!(seen.model, ModelStatus::Unanswered(NO_OWN_AGENT.to_owned()));
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(found.hits.len(), 1);
    let advice = "meaning was left out, as the model did not answer: the words were searched; search again, and \
                  look at `sift status` if this stays";
    assert_eq!(found.partial.as_deref(), Some(advice));
    Ok(())
}

#[test]
fn a_load_waits_past_its_patience_while_the_agent_loads_the_model_and_ends_once_it_stands() -> Tested {
    let agent = ToldAgent::default();
    let (rig, package, engine) = modelled_rig(&agent)?;
    told_model(&agent, package, None, HostingStands::Loading, "");
    let statuses = || agent.heard().iter().filter(|ask| matches!(ask, EngineAsk::Status)).count();
    let ended = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| engine.call(&Call::Load(Duration::from_secs(1))));
        until(|| statuses() >= 1);
        rig.clock.advance(Duration::from_secs(5));
        let seen = statuses();
        until(|| statuses() >= seen.saturating_add(3));
        told_model(&agent, package, None, HostingStands::In, "");
        waiting.join().ok()
    });
    let ready = ModelStatus::Ready { device: "the processor".to_owned(), note: None };
    assert_eq!(ended, Some(Ok(Reply::Loaded(Models { model: ready, ranker: ModelStatus::Unset }))));
    let sought = agent.heard().into_iter().find(|ask| matches!(ask, EngineAsk::Sought { .. }));
    assert_eq!(sought, Some(EngineAsk::Sought { models: vec![1] }));
    Ok(())
}

#[test]
fn a_load_whose_patience_is_over_ends_at_once_where_no_agent_is_loading_the_model() -> Tested {
    let agent = ToldAgent::default();
    let (_rig, _package, engine) = modelled_rig(&agent)?;
    let unloaded = Models { model: ModelStatus::Unloaded, ranker: ModelStatus::Unset };
    assert_eq!(engine.call(&Call::Load(Duration::ZERO))?, Reply::Loaded(unloaded));
    Ok(())
}

#[test]
fn a_stop_ends_a_wait_for_the_models_and_says_that_the_engine_was_stopped() -> Tested {
    let agent = ToldAgent::default();
    let (_rig, package, engine) = modelled_rig(&agent)?;
    told_model(&agent, package, None, HostingStands::Loading, "");
    let ended = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| engine.call(&Call::Load(Duration::ZERO)));
        until(|| agent.heard().iter().any(|ask| matches!(ask, EngineAsk::Sought { .. })));
        let stopping = engine.call(&Call::Stop);
        (stopping, waiting.join().ok())
    });
    let said = "the engine was stopped while it started the models: run `sift setup` again to see that they run";
    assert_eq!(ended, (Ok(Reply::Stopping { note: None }), Some(Err(Fault::Failed(said.to_owned())))));
    Ok(())
}

fn works(agent: &ToldAgent) -> Vec<bool> {
    let told = |ask| if let EngineAsk::Works { busy } = ask { Some(busy) } else { None };
    agent.heard().into_iter().filter_map(told).collect()
}

#[test]
fn an_agent_is_told_once_that_the_engine_works_and_once_that_it_rests() -> Tested {
    let agent = ToldAgent::default();
    let (rig, _package, engine) = modelled_rig(&agent)?;
    status(&engine)?;
    let folder = rig.folder("empty", &[])?;
    rig.add("empty", &folder)?;
    sync(&engine, &[], Wait::Meaning)?;
    sync(&engine, &[], Wait::Meaning)?;
    until(|| engine.idle() == Duration::ZERO || works(&agent) == [true]);
    until(|| {
        engine.rest();
        works(&agent).len() > 1
    });
    engine.rest();
    status(&engine)?;
    assert_eq!(works(&agent), [true, false]);
    sync(&engine, &[], Wait::Meaning)?;
    status(&engine)?;
    assert_eq!(works(&agent), [true, false, true]);
    Ok(())
}

#[test]
fn a_sync_tells_the_agents_of_a_changed_reading_model_that_the_engine_works_before_its_first_page_call() -> Tested {
    let agent = ToldAgent::default();
    let gate = Gate::closed();
    agent.hold_calls(&gate);
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp", "b.bmp"])?;
    scans.reader()?;
    unhost(&scans.rig);
    let mut chosen = scans.options()?;
    chosen.agent = agent.own();
    let engine = scans.engine_with(chosen)?;
    only(&engine, "scans", Wait::Words)?;
    let called = |ask: &EngineAsk| matches!(ask, EngineAsk::Call(_));
    until(|| agent.connection(1).iter().any(called));
    scans.reader_of("other")?;
    engine.call(&Call::Collections)?;
    gate.open();
    only(&engine, "scans", Wait::Nothing)?;
    until(|| agent.connection(2).iter().any(called));
    let told: Vec<bool> = agent
        .connection(2)
        .iter()
        .take_while(|ask| !called(ask))
        .filter_map(|ask| if let EngineAsk::Works { busy } = ask { Some(*busy) } else { None })
        .collect();
    assert_eq!(told, [true]);
    waits(&engine, "scans", |pages| pages.held.documents == 0);
    Ok(())
}

#[test]
fn a_load_asks_for_the_models_that_rank_and_encode_and_not_for_the_layout_of_the_reading_model() -> Tested {
    let agent = ToldAgent::default();
    let scans = Scans::new()?;
    scans.rig.model()?;
    scans.reader()?;
    unhost(&scans.rig);
    let mut chosen = scans.options()?;
    chosen.agent = agent.own();
    let engine = scans.engine_with(chosen)?;
    engine.call(&Call::Load(Duration::ZERO))?;
    let sought = |ask| if let EngineAsk::Sought { models } = ask { Some(models) } else { None };
    status(&engine)?;
    assert_eq!(agent.heard().into_iter().filter_map(sought).collect::<Vec<_>>(), [vec![1]]);
    Ok(())
}

#[test]
fn a_second_load_names_the_models_again_to_a_joined_agent_before_it_seeks_them() -> Tested {
    let agent = ToldAgent::default();
    let (rig, package, engine) = modelled_rig(&agent)?;
    told_model(&agent, package, None, HostingStands::Out, "it does not fit");
    status(&engine)?;
    let failed = ModelStatus::Failed("it does not fit".to_owned());
    let loaded = Reply::Loaded(Models { model: failed, ranker: ModelStatus::Unset });
    assert_eq!(engine.call(&Call::Load(Duration::ZERO))?, loaded);
    assert_eq!(engine.call(&Call::Load(Duration::ZERO))?, loaded);
    let folder = rig.home.read()?.model.package().cloned().ok_or("a model was set")?;
    let folder = folder.to_string_lossy().into_owned();
    let used = PackageAt { hash: package, kind: ModelKind::Embedding, folder };
    let named = EngineAsk::Uses { model: 1, package: used, beside: None };
    let sought = EngineAsk::Sought { models: vec![1] };
    let told: Vec<EngineAsk> = agent
        .heard()
        .into_iter()
        .filter(|ask| matches!(ask, EngineAsk::Uses { .. } | EngineAsk::Sought { .. }))
        .collect();
    assert_eq!(told, [named.clone(), named.clone(), sought.clone(), named, sought]);
    Ok(())
}

#[test]
fn a_load_does_not_dial_an_agent_again_that_just_failed_to_name_its_models_to_it() -> Tested {
    let rig = Rig::new()?;
    rig.model()?;
    let dialled = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&dialled);
    let mut chosen = options(&rig);
    chosen.agent = Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        Err(WorkerFault::Unreachable(NO_OWN_AGENT.to_owned()))
    });
    let engine = Engine::open(rig.home, chosen, Arc::new(Unplugged))?;
    status(&engine)?;
    let away = ModelStatus::Unanswered(NO_OWN_AGENT.to_owned());
    let loaded = Reply::Loaded(Models { model: away, ranker: ModelStatus::Unset });
    assert_eq!(engine.call(&Call::Load(Duration::ZERO))?, loaded);
    assert_eq!(dialled.load(Ordering::SeqCst), 1);
    Ok(())
}
