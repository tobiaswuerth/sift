use std::io;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sift_agent::workers::WorkerLeave;
use sift_core::held::locked;
use sift_core::time::Moment;
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, VERSION, WorkerNews, WorkerOrder};
use sift_testkit::clock::until;
use sift_testkit::machine::FakePricer;

use crate::piped::{Departure, Engine, Peer, Program, Served, TOKEN, package_used, served, served_priced, sought};
use crate::rig::{Lane, call, loaded, package, rows};

const ROWED_GROUP: u32 = 0;
const READING_GROUP: u32 = 2;
const CALL_OVERDUE: &str =
    "a call took ten times as long as calls of this model take here, and the model worker was ended";
const HUNG: &str = "the model worker gave no sign for ten seconds and was ended";
const OVERDUE: &str =
    "the load took ten times as long as a load of this model ever took here, and the model worker was ended";

fn joined_engine(served: &Served) -> io::Result<Engine> {
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    Ok(engine)
}

fn started(served: &Served) -> io::Result<Peer> {
    let mut peer = served.peers.recv().map_err(io::Error::other)?;
    assert_eq!(peer.order(), Some(WorkerOrder::Hello { version: VERSION }));
    assert!(matches!(peer.order(), Some(WorkerOrder::Load(_))));
    Ok(peer)
}

fn departed(served: &Served) -> Vec<Departure> {
    locked(&served.departures).clone()
}

fn loaded_with_a_call(served: &Served, engine: &mut Engine) -> io::Result<Peer> {
    sought(engine);
    let mut worker = started(served)?;
    worker.say(&loaded(1, &package_used()));
    assert!(matches!(engine.told(), Some(AgentTold::Facts { .. })));
    engine.ask(&call(100, 7, Lane::Bulk, rows()));
    assert!(matches!(worker.order(), Some(WorkerOrder::Call(_))));
    Ok(worker)
}

#[test]
fn at_the_agents_end_every_worker_is_told_bye_once_and_ended_in_order() -> io::Result<()> {
    let mut served = served(Program::There);
    let mut engine = joined_engine(&served)?;
    let reading = package(2, ModelKind::Reading);
    engine.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    engine.ask(&EngineAsk::Uses { model: 8, package: reading, beside: None });
    engine.ask(&EngineAsk::Sought { models: vec![7] });
    let mut rowed = started(&served)?;
    engine.ask(&EngineAsk::Sought { models: vec![8] });
    let mut decoder = started(&served)?;
    engine.ask(&EngineAsk::End);
    served.assert_returned();
    for peer in [&mut rowed, &mut decoder] {
        assert_eq!([peer.order(), peer.order()], [Some(WorkerOrder::Bye), None]);
    }
    let ended: Vec<_> = departed(&served).into_iter().filter(|one| matches!(one, Departure::Ended(..))).collect();
    let in_order = |group| Departure::Ended(group, WorkerLeave::InOrder);
    assert_eq!(ended, [in_order(ROWED_GROUP), in_order(READING_GROUP)]);
    drop(rowed);
    served.close(engine, Some(decoder));
    Ok(())
}

const fn at_once() -> [Departure; 1] {
    [Departure::Ended(ROWED_GROUP, WorkerLeave::AtOnce)]
}

#[test]
fn a_worker_emptied_by_an_unload_is_ended_at_once() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = joined_engine(&served)?;
    sought(&mut engine);
    let mut old = started(&served)?;
    old.say(&WorkerNews::Unloaded { model: 1 });
    let new = started(&served)?;
    assert_eq!(old.order(), None);
    assert_eq!(departed(&served), at_once());
    drop(old);
    served.close(engine, Some(new));
    Ok(())
}

fn assert_told_after_time_passed(served: &Served, engine: &mut Engine, span: Duration, expected: AgentTold) {
    served.now.store(Moment::at(0).after(span).nanos(), Ordering::SeqCst);
    engine.ask(&EngineAsk::Status);
    let verdict = std::iter::from_fn(|| engine.told())
        .find(|told| matches!(told, AgentTold::Failed { .. } | AgentTold::Unable { .. }));
    assert_eq!(verdict, Some(expected));
    until(|| departed(served).len() >= at_once().len());
    assert_eq!(departed(served).get(..1), Some(&at_once()[..]));
}

fn failed_as(reason: &str) -> AgentTold {
    AgentTold::Failed { call: 100, model: 7, reason: reason.to_owned() }
}

fn assert_worker_ended_after_ten_seconds(pricer: FakePricer, reason: &str) -> io::Result<()> {
    let served = served_priced(Program::There, pricer);
    let mut engine = joined_engine(&served)?;
    let worker = loaded_with_a_call(&served, &mut engine)?;
    assert_told_after_time_passed(&served, &mut engine, Duration::from_secs(10), failed_as(reason));
    drop(worker);
    let next = started(&served)?;
    served.close(engine, Some(next));
    Ok(())
}

#[test]
fn a_worker_that_gives_no_sign_for_ten_seconds_is_ended_at_once_as_hung() -> io::Result<()> {
    let slow_calls = FakePricer { each: 4.0, ..FakePricer::default() };
    assert_worker_ended_after_ten_seconds(slow_calls, HUNG)
}

#[test]
fn a_call_that_takes_ten_times_what_it_should_ends_its_worker_at_once_as_overdue() -> io::Result<()> {
    assert_worker_ended_after_ten_seconds(FakePricer::default(), CALL_OVERDUE)
}

#[test]
fn a_load_that_takes_ten_times_its_usual_time_ends_its_worker_at_once_as_overdue() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = joined_engine(&served)?;
    engine.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    engine.ask(&call(100, 7, Lane::Bulk, rows()));
    engine.ask(&EngineAsk::Sought { models: vec![7] });
    let worker = started(&served)?;
    let reason = format!(
        "the model cannot be loaded on any device of this agent: the fake processor could not load it: {OVERDUE}"
    );
    let unable = AgentTold::Unable { call: 100, model: 7, reason };
    assert_told_after_time_passed(&served, &mut engine, Duration::from_secs(2), unable);
    drop(worker);
    served.close(engine, None);
    Ok(())
}

#[test]
fn a_worker_whose_device_left_is_ended_at_once() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = joined_engine(&served)?;
    sought(&mut engine);
    let worker = started(&served)?;
    served.devices.set(Vec::new());
    served.read_again.send(()).map_err(|_gone| io::Error::other("the agent is gone"))?;
    until(|| departed(&served).len() >= at_once().len());
    assert_eq!(departed(&served), at_once());
    drop(worker);
    served.close(engine, None);
    Ok(())
}
