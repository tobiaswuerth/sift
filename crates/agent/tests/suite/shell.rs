use std::io::{self, Read, Write, pipe};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::time::Duration;

use sift_agent::greeting::{EngineWires, MOST_GREETINGS, Vicinity};
use sift_agent::serving::{AgentStay, WORKER_ORDERS_AHEAD};
use sift_core::time::Moment;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelKind, VERSION, WorkerOrder};
use sift_testkit::clock::until;
use sift_testkit::machine::FakePricer;

use crate::links::ready;
use crate::piped::{
    Departure, Engine, Knock, ON_THE_WAY, Peer, Program, Served, Settled, TOKEN, package_used, served, served_gated,
    served_priced, served_staying,
};
use crate::rig::{Lane, call, crops, loaded, loaded_seating, package, rows};

const UNGREETED: &str = "the caller did not begin with an engine's greeting: use the same sift on both ends";
pub(crate) const UNGREETED_IN_TIME: &str = "the caller did not greet as an engine in time: try again";
const UNTRUSTED: &str = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";
const WORKER_DEAF: &str = "the model worker took no order for ten seconds and was ended";
const CALLS: u64 = 100;

pub(crate) fn joined_engine(served: &Served) -> io::Result<Engine> {
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    Ok(engine)
}

pub(crate) fn answered_state(engine: &mut Engine) {
    engine.ask(&EngineAsk::Status);
    assert!(std::iter::from_fn(|| engine.told()).any(|told| matches!(told, AgentTold::State(_))));
}

fn reading_with_many_crops(served: &Served) -> io::Result<(Engine, Peer)> {
    let mut engine = joined_engine(served)?;
    let reading = package(2, ModelKind::Reading);
    engine.ask(&EngineAsk::Uses { model: 7, package: reading.clone(), beside: None });
    engine.ask(&EngineAsk::Sought { models: vec![7] });
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    worker.say(&loaded_seating(1, &reading, MANY_SEATS));
    assert!(std::iter::from_fn(|| engine.told()).any(|told| matches!(told, AgentTold::Facts { .. })));
    for id in 0..CALLS {
        engine.ask(&call(id, 7, Lane::Bulk, crops()));
    }
    answered_state(&mut engine);
    Ok((engine, worker))
}

const MANY_SEATS: u32 = 200;

fn many_seats() -> FakePricer {
    FakePricer { seats: MANY_SEATS, ..FakePricer::default() }
}

fn later(served: &Served, seconds: u64) {
    let at = Moment::at(0).after(Duration::from_secs(seconds)).nanos();
    served.now.store(at, Ordering::SeqCst);
}

fn called_of(worker: &mut Peer, most: usize) -> usize {
    let orders = std::iter::from_fn(|| worker.order());
    orders
        .take_while(|order| !matches!(order, WorkerOrder::Bye))
        .filter(|order| matches!(order, WorkerOrder::Call(_)))
        .take(most)
        .count()
}

#[test]
fn more_orders_than_are_queued_ahead_are_passed_on_to_a_worker_that_still_takes_them() -> io::Result<()> {
    assert!(u64::try_from(WORKER_ORDERS_AHEAD).unwrap_or(u64::MAX) < CALLS);
    let (served, gate) = served_gated(many_seats());
    let (mut engine, mut worker) = reading_with_many_crops(&served)?;
    later(&served, 5);
    answered_state(&mut engine);
    gate.release();
    answered_state(&mut engine);
    let first = called_of(&mut worker, WORKER_ORDERS_AHEAD / 2);
    answered_state(&mut engine);
    let rest = called_of(&mut worker, WORKER_ORDERS_AHEAD / 2);
    answered_state(&mut engine);
    let calls = usize::try_from(CALLS).unwrap_or(0);
    assert_eq!(first + rest + called_of(&mut worker, calls - WORKER_ORDERS_AHEAD), calls);
    later(&served, 60);
    answered_state(&mut engine);
    assert_eq!(served.departures.lock().map(|held| held.len()).ok(), Some(0));
    served.close(engine, Some(worker));
    Ok(())
}

#[test]
fn a_worker_that_takes_no_order_for_ten_seconds_is_ended_once() -> io::Result<()> {
    let (served, gate) = served_gated(many_seats());
    let (mut engine, worker) = reading_with_many_crops(&served)?;
    later(&served, 11);
    engine.ask(&EngineAsk::Status);
    let failed = std::iter::from_fn(|| engine.told()).find(|told| matches!(told, AgentTold::Failed { .. }));
    assert!(matches!(failed, Some(AgentTold::Failed { reason, .. }) if reason == WORKER_DEAF));
    let again = served.peers.recv().map_err(io::Error::other)?;
    answered_state(&mut engine);
    let ended =
        served.departures.lock().map(|held| held.iter().filter(|one| matches!(one, Departure::Ended(..))).count());
    assert_eq!(ended.ok(), Some(1));
    gate.release();
    drop(worker);
    served.close(engine, Some(again));
    Ok(())
}

struct TrickleReader {
    now: Arc<AtomicU64>,
    left: usize,
}

impl Read for TrickleReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(first) = buf.first_mut().filter(|_| self.left > 0) else { return Ok(0) };
        *first = 0;
        self.left = self.left.saturating_sub(1);
        let second = Moment::at(self.now.load(Ordering::SeqCst)).after(Duration::from_secs(1));
        self.now.store(second.nanos(), Ordering::SeqCst);
        Ok(1)
    }
}

pub(crate) fn knocked(served: &Served, from: Box<dyn Read + Send>) -> io::Result<(io::PipeReader, Arc<AtomicBool>)> {
    let (told, to) = pipe()?;
    let hung_up = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&hung_up);
    let wires = EngineWires {
        to: Box::new(to),
        from: ready(from),
        hang_up: Box::new(move || flag.store(true, Ordering::SeqCst)),
        caller: Vicinity::Near,
    };
    let arriving = Knock::Arrival(Box::new(move || Ok(wires)));
    served.doorway.send(arriving).map_err(|_gone| io::Error::other("the agent is gone"))?;
    Ok((told, hung_up))
}

#[test]
fn a_greeting_that_trickles_is_cut_after_five_seconds_of_the_agents_clock() -> io::Result<()> {
    let served = served(Program::There);
    let trickle = TrickleReader { now: Arc::clone(&served.now), left: 30 };
    let (mut told, hung_up) = knocked(&served, Box::new(trickle))?;
    let expected = AgentTold::NotNow { call: 0, reason: UNGREETED_IN_TIME.to_owned() };
    assert_eq!(receive::<AgentTold>(&mut told).ok().flatten(), Some(expected));
    until(|| hung_up.load(Ordering::SeqCst));
    assert_eq!(Moment::at(served.now.load(Ordering::SeqCst)), Moment::at(0).after(Duration::from_secs(5)));
    let engine = joined_engine(&served)?;
    served.close(engine, None);
    Ok(())
}

#[test]
fn a_greeting_longer_than_its_bound_is_refused() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = served.connect(Settled::Ready)?;
    engine.asks.write_all(&(1_u64 << 20).to_le_bytes())?;
    engine.asks.write_all(&[0; 8])?;
    let reason = format!("{UNGREETED}: a message larger than 64 KiB was announced");
    assert_eq!(engine.told(), Some(AgentTold::Refused { call: 0, reason }));
    served.close(engine, None);
    Ok(())
}

#[test]
fn a_caller_past_the_greetings_at_once_is_dropped_unanswered() -> io::Result<()> {
    let served = served(Program::There);
    let (greeting, started) = channel();
    let mut silent = Vec::new();
    for _ in 0..MOST_GREETINGS {
        let (from, asks) = pipe()?;
        let (told, to) = pipe()?;
        let wires =
            EngineWires { to: Box::new(to), from: ready(from), hang_up: Box::new(|| {}), caller: Vicinity::Near };
        let began = greeting.clone();
        let arriving = Knock::Arrival(Box::new(move || {
            began.send(()).ok();
            Ok(wires)
        }));
        served.doorway.send(arriving).map_err(|_gone| io::Error::other("the agent is gone"))?;
        silent.push((asks, told));
    }
    for _ in 0..MOST_GREETINGS {
        started.recv().map_err(io::Error::other)?;
    }
    let mut late = served.connect(Settled::Ready)?;
    assert_eq!(late.told(), None);
    drop(silent);
    served.close(late, None);
    Ok(())
}

#[test]
fn a_close_with_the_agents_token_ends_the_agent() -> io::Result<()> {
    let mut served = served(Program::There);
    let mut ender = served.connect(Settled::Ready)?;
    ender.ask(&EngineAsk::Close { token: TOKEN.to_owned() });
    served.assert_returned();
    served.close(ender, None);
    Ok(())
}

#[test]
fn a_close_with_another_token_is_refused_and_the_agent_goes_on() -> io::Result<()> {
    let served = served(Program::There);
    let mut ender = served.connect(Settled::Ready)?;
    ender.ask(&EngineAsk::Close { token: "cedar-token".to_owned() });
    assert_eq!(ender.told(), Some(AgentTold::Refused { call: 0, reason: UNTRUSTED.to_owned() }));
    let engine = joined_engine(&served)?;
    served.close(engine, None);
    Ok(())
}

#[test]
fn a_far_callers_package_without_a_copy_under_the_agents_folder_leaves_a_near_engines_model() -> io::Result<()> {
    let served = served(Program::There);
    let mut near = joined_engine(&served)?;
    near.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    let mut far = served.connect_from(Settled::Ready, Vicinity::Far)?;
    far.ask(&EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "afar".to_owned() });
    assert!(matches!(far.told(), Some(AgentTold::Joined { .. })));
    far.ask(&EngineAsk::Uses { model: 3, package: package_used(), beside: None });
    far.ask(&call(100, 3, Lane::Bulk, rows()));
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    assert_eq!(worker.order(), Some(WorkerOrder::Hello { version: VERSION }));
    assert!(matches!(worker.order(), Some(WorkerOrder::Load(load)) if load.package == package_used().folder));
    drop(near);
    served.close(far, Some(worker));
    Ok(())
}

#[test]
fn a_far_callers_package_that_the_agent_holds_no_copy_of_fails_its_calls() -> io::Result<()> {
    let served = served(Program::There);
    let mut far = served.connect_from(Settled::Ready, Vicinity::Far)?;
    far.ask(&EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "afar".to_owned() });
    assert!(matches!(far.told(), Some(AgentTold::Joined { .. })));
    far.ask(&EngineAsk::Uses { model: 3, package: package_used(), beside: None });
    far.ask(&call(100, 3, Lane::Bulk, rows()));
    let unable = |told: Option<AgentTold>| {
        let Some(AgentTold::Unable { call, model, .. }) = told else { return None };
        Some((call, model))
    };
    assert_eq!([unable(far.told()), unable(far.told())], [Some((0, 3)), Some((100, 3))]);
    served.close(far, None);
    Ok(())
}

#[test]
fn an_agent_that_stays_is_still_there_after_its_last_engine_left_long_ago() -> io::Result<()> {
    let served = served_staying(AgentStay::Always);
    let mut first = joined_engine(&served)?;
    let mut second = joined_engine(&served)?;
    first.ask(&EngineAsk::Bye);
    later(&served, 60);
    second.ask(&EngineAsk::Bye);
    let mut third = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(third.told(), Some(AgentTold::Joined { .. })));
    drop((first, second));
    served.close(third, None);
    Ok(())
}

fn silent_caller(
    doorway: &std::sync::mpsc::Sender<Knock>,
    began: std::sync::mpsc::Sender<()>,
) -> io::Result<SilentEnds> {
    let (from, asks) = pipe()?;
    let (told, to) = pipe()?;
    let wires = EngineWires { to: Box::new(to), from: ready(from), hang_up: Box::new(|| {}), caller: Vicinity::Near };
    let arriving = Knock::Arrival(Box::new(move || {
        began.send(()).ok();
        Ok(wires)
    }));
    doorway.send(arriving).map_err(|_gone| io::Error::other("the agent is gone"))?;
    Ok(SilentEnds { asks, told })
}

struct SilentEnds {
    asks: io::PipeWriter,
    told: io::PipeReader,
}

#[test]
fn each_door_counts_the_greetings_that_are_under_way_by_itself() -> io::Result<()> {
    let served = served(Program::There);
    let (greeting, started) = channel();
    let mut silent = Vec::new();
    for _ in 0..MOST_GREETINGS {
        silent.push(silent_caller(&served.doorway, greeting.clone())?);
    }
    for _ in 0..MOST_GREETINGS {
        started.recv().map_err(io::Error::other)?;
    }
    let other = silent_caller(&served.other_doorway, greeting)?;
    started.recv().map_err(io::Error::other)?;
    let SilentEnds { mut asks, mut told } = other;
    send(&mut asks, &EngineAsk::Join { version: VERSION, token: TOKEN.to_owned(), engine: "the test".to_owned() })?;
    assert!(matches!(receive::<AgentTold>(&mut told).ok().flatten(), Some(AgentTold::Joined { .. })));
    drop(silent);
    served.close(Engine { asks, told, hung_up: Arc::new(AtomicBool::new(false)) }, None);
    Ok(())
}

#[test]
fn a_worker_that_no_longer_reads_its_orders_is_left_to_its_own_end() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = joined_engine(&served)?;
    engine.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    engine.ask(&EngineAsk::Sought { models: vec![7] });
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    worker.say(&loaded(1, &package_used()));
    assert!(std::iter::from_fn(|| engine.told()).any(|told| matches!(told, AgentTold::Facts { .. })));
    let news = worker.stop_reading();
    engine.ask(&call(100, 7, Lane::Bulk, rows()));
    engine.ask(&call(101, 7, Lane::Bulk, rows()));
    answered_state(&mut engine);
    drop(news);
    let failed = std::iter::from_fn(|| engine.told()).find(|told| matches!(told, AgentTold::Failed { .. }));
    let reason = "the model worker ended".to_owned();
    assert_eq!(failed, Some(AgentTold::Failed { call: 100, model: 7, reason }));
    let again = served.peers.recv().map_err(io::Error::other)?;
    served.close(engine, Some(again));
    Ok(())
}

#[test]
fn a_package_on_its_way_is_known_as_such_to_the_machine_before_the_model_is_named() -> io::Result<()> {
    let refusing = FakePricer { refused: Some("nothing to price yet".to_owned()), ..FakePricer::default() };
    let served = served_priced(Program::There, refusing);
    let mut engine = joined_engine(&served)?;
    let coming = PackageAt { folder: ON_THE_WAY.to_owned(), ..package_used() };
    engine.ask(&EngineAsk::Uses { model: 7, package: coming, beside: None });
    engine.ask(&EngineAsk::Status);
    let told = engine.told();
    let Some(AgentTold::State(state)) = &told else { return Err(io::Error::other(format!("{told:?}"))) };
    let hostings: Vec<_> = state.hostings.iter().map(|one| one.stands).collect();
    assert_eq!(hostings, [HostingStands::Fetching]);
    served.close(engine, None);
    Ok(())
}
