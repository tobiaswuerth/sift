use std::io;
use std::sync::atomic::Ordering;

use sift_agent::calls::MOST_IN_HAND;
use sift_agent::serving::WORKER_ORDERS_AHEAD;
use sift_agent::workers::WorkerLeave;
use sift_core::held::locked;
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::stream::receive;
use sift_proto::worker::{ModelKind, VERSION, WorkerNews, WorkerOrder};
use sift_testkit::machine::FakePricer;

use crate::piped::{
    Departure, Engine, Peer, Program, Served, Setting, TOKEN, package_used, served, served_as, served_gated, sought,
    usual,
};
use crate::rig::{Lane, call, crops, loaded, loaded_seating, package, rows};

const WORKER_GONE: &str = "the model worker ended";
const WORKER_DEAF: &str = "the model worker took no order for ten seconds and was ended";
const UNREADABLE: [u8; 16] = [0xff; 16];
const CROPS: u64 = 100;

fn joined(served: &Served) -> io::Result<Engine> {
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    Ok(engine)
}

fn served_without(thread: &'static str) -> Served {
    served_as(Setting { unstarted: Some(thread), ..usual() })
}

fn failure(engine: &mut Engine) -> Option<AgentTold> {
    std::iter::from_fn(|| engine.told()).find(|told| matches!(told, AgentTold::Failed { .. }))
}

const fn failed(call: u64, reason: String) -> AgentTold {
    AgentTold::Failed { call, model: 7, reason }
}

fn departures(served: &Served) -> Vec<Departure> {
    locked(&served.departures).clone()
}

#[test]
fn an_engine_that_no_thread_can_be_started_for_is_let_go_and_the_next_one_is_served() -> io::Result<()> {
    for (thread, rests) in [("sift-agent-told", 0), ("sift-agent-engine", 1)] {
        let served = served_without(thread);
        let mut lost = served.connect(crate::piped::Settled::Ready)?;
        if thread == "sift-agent-told" {
            lost.ask(&EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "lost".to_owned() });
        }
        assert_eq!(lost.told(), None);
        let next = joined(&served)?;
        assert_eq!(served.door_rests.load(Ordering::SeqCst), rests);
        served.close(next, None);
    }
    Ok(())
}

#[test]
fn a_worker_that_no_thread_can_be_started_for_is_ended_at_once_and_told_with_why() -> io::Result<()> {
    for thread in ["sift-agent-worker", "sift-agent-orders"] {
        let served = served_without(thread);
        let mut engine = joined(&served)?;
        sought(&mut engine);
        let reason = "the model cannot be loaded on any device of this agent: the fake processor could not load it: \
                      no thread is free: it is tried there again after 10 s"
            .to_owned();
        assert_eq!(engine.told(), Some(AgentTold::Unable { call: 0, model: 7, reason }));
        assert_eq!(departures(&served), [Departure::Ended(0, WorkerLeave::AtOnce)]);
        served.close(engine, None);
    }
    Ok(())
}

fn reading_with(served: &Served, seats: u32) -> io::Result<(Engine, Peer)> {
    let mut engine = joined(served)?;
    let reading = package(1, ModelKind::Reading);
    engine.ask(&EngineAsk::Uses { model: 7, package: reading.clone(), beside: None });
    engine.ask(&EngineAsk::Sought { models: vec![7] });
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    worker.say(&loaded_seating(1, &reading, seats));
    assert!(matches!(engine.told(), Some(AgentTold::Facts { .. })));
    Ok((engine, worker))
}

fn loaded_with_a_call(served: &Served) -> io::Result<(Engine, Peer)> {
    let mut engine = joined(served)?;
    sought(&mut engine);
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    worker.say(&loaded(1, &package_used()));
    assert!(matches!(engine.told(), Some(AgentTold::Facts { .. })));
    engine.ask(&call(100, 7, Lane::Bulk, rows()));
    Ok((engine, worker))
}

#[test]
fn a_worker_whose_news_cannot_be_read_is_ended_and_its_call_told_with_why() -> io::Result<()> {
    let served = served(Program::There);
    let (mut engine, mut worker) = loaded_with_a_call(&served)?;
    assert_eq!(worker.order(), Some(WorkerOrder::Hello { version: VERSION }));
    assert!(matches!(worker.order(), Some(WorkerOrder::Load(_))));
    assert!(matches!(worker.order(), Some(WorkerOrder::Call(_))));
    worker.babble(&UNREADABLE)?;
    let unread = receive::<WorkerNews>(&mut &UNREADABLE[..]).err().map_or_else(String::new, |error| error.to_string());
    assert_eq!(failure(&mut engine), Some(failed(100, format!("{WORKER_GONE}: {unread}"))));
    let next = served.peers.recv().map_err(io::Error::other)?;
    served.close(engine, Some(next));
    Ok(())
}

#[test]
fn a_worker_that_leaves_more_orders_untaken_than_can_wait_is_ended_as_deaf() -> io::Result<()> {
    let (served, gate) = served_gated(FakePricer::default());
    let (mut engine, mut worker) = reading_with(&served, 1)?;
    engine.ask(&call(100, 7, Lane::Bulk, crops()));
    let bound = WORKER_ORDERS_AHEAD.saturating_add(MOST_IN_HAND);
    worker.say(&WorkerNews::Waits { model: 1 });
    for _ in 0..=bound {
        worker.say(&WorkerNews::Turned { model: 1, micros: 1, waits: true });
    }
    assert_eq!(failure(&mut engine), Some(failed(100, WORKER_DEAF.to_owned())));
    let next = served.peers.recv().map_err(io::Error::other)?;
    assert_eq!(departures(&served), [Departure::Ended(2, WorkerLeave::AtOnce)]);
    gate.release();
    drop(worker);
    served.close(engine, Some(next));
    Ok(())
}

#[test]
fn orders_that_wait_for_a_worker_that_reads_no_more_are_dropped_and_the_next_one_has_its_calls() -> io::Result<()> {
    let (served, gate) = served_gated(FakePricer { seats: 200, ..FakePricer::default() });
    let (mut engine, worker) = reading_with(&served, 200)?;
    for id in 1..=CROPS {
        engine.ask(&call(id, 7, Lane::Bulk, crops()));
    }
    engine.ask(&EngineAsk::Status);
    assert!(matches!(engine.told(), Some(AgentTold::State(_))));
    let news = worker.stop_reading();
    gate.release();
    served.join_first("sift-agent-orders");
    engine.ask(&EngineAsk::Status);
    assert!(matches!(engine.told(), Some(AgentTold::State(_))));
    assert_eq!(departures(&served), []);
    drop(news);
    let mut next = served.peers.recv().map_err(io::Error::other)?;
    next.say(&loaded_seating(1, &package(1, ModelKind::Reading), 200));
    let orders = std::iter::from_fn(|| next.order());
    let mut calls = orders.filter_map(|order| if let WorkerOrder::Call(call) = order { Some(call) } else { None });
    assert_eq!(calls.next().map(|call| call.head.id), Some(CROPS + 1));
    drop(calls);
    served.close(engine, Some(next));
    Ok(())
}
