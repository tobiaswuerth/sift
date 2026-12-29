use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::time::Duration;

use sift_agent::greeting::{ENGINE_GREETING, EngineDoor};
use sift_agent::listening::{LoopbackDoor, TrustedDoor};
use sift_agent::machine::MOST_ENGINES;
use sift_agent::serving::{AgentMeans, AgentStay, serve};
use sift_core::time::Clock;
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, VERSION, WorkerNews, WorkerOrder};
use sift_testkit::clock::{Still, Ticking, until};
use sift_testkit::machine::{FakeDevices, FakePricer};
use sift_testkit::vouched::{joined, presented};

use crate::piped::{
    Departures, Handles, PipedStarter, Program, TOKEN, assert_hello_and_load, joined_all, lying, package_used, served,
    sought, spawning,
};
use crate::rig::{Lane, call, loaded, package, rows};

#[test]
fn what_an_ended_worker_still_says_does_not_end_the_worker_that_replaced_it() -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    sought(&mut engine);
    let mut old = served.peers.recv().map_err(io::Error::other)?;
    assert_hello_and_load(&mut old);
    old.say(&WorkerNews::Unloaded { model: 1 });
    assert_eq!(old.order(), None);
    let mut new = served.peers.recv().map_err(io::Error::other)?;
    assert_hello_and_load(&mut new);
    old.say(&WorkerNews::Failed { call: 0, model: 0, reason: "late words".to_owned() });
    drop(old);
    served.join_first("sift-agent-worker");
    new.say(&loaded(1, &package_used()));
    assert!(matches!(engine.told(), Some(AgentTold::Facts { model: 7, .. })));
    engine.ask(&call(100, 7, Lane::Bulk, rows()));
    assert!(matches!(new.order(), Some(WorkerOrder::Call(sent)) if sent.head.id == 1));
    served.close(engine, Some(new));
    Ok(())
}

#[test]
fn a_worker_that_cannot_be_started_fails_the_calls_that_wait_for_its_model() -> io::Result<()> {
    let served = served(Program::Missing);
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    engine.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    engine.ask(&call(100, 7, Lane::Bulk, rows()));
    engine.ask(&EngineAsk::Sought { models: vec![7] });
    let reason =
        "the model cannot be loaded on any device of this agent: the fake processor could not load it: no program: \
         it is tried there again after 10 s"
            .to_owned();
    assert_eq!(engine.told(), Some(AgentTold::Unable { call: 100, model: 7, reason }));
    served.close(engine, None);
    Ok(())
}

fn assert_refused(version: u32, token: &str, reason: &str) -> io::Result<()> {
    let served = served(Program::There);
    let mut engine = served.greeted(version, token)?;
    assert_eq!(engine.told(), Some(AgentTold::Refused { call: 0, reason: reason.to_owned() }));
    assert_eq!(engine.told(), None);
    until(|| engine.hung_up.load(Ordering::SeqCst));
    served.close(engine, None);
    Ok(())
}

#[test]
fn an_engine_with_another_token_is_refused_and_hung_up_on() -> io::Result<()> {
    let reason = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";
    assert_refused(VERSION, "cedar-token", reason)?;
    assert_refused(VERSION, "amber-toke", reason)
}

#[test]
fn an_engine_of_another_release_is_refused_with_what_to_do() -> io::Result<()> {
    let reason = "the engine is of another release of sift than the agent: end the agent on its machine with `sift agent \
         --end`; sift's own agent is started anew by the next call, one that listens is started there by hand";
    assert_refused(VERSION + 1, TOKEN, reason)
}

#[test]
fn an_engine_past_the_bound_is_told_that_the_agent_is_full() -> io::Result<()> {
    let served = served(Program::There);
    let mut seated = Vec::new();
    for _ in 0..MOST_ENGINES {
        let mut engine = served.greeted(VERSION, TOKEN)?;
        assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
        seated.push(engine);
    }
    let mut late = served.greeted(VERSION, TOKEN)?;
    let reason = "the agent serves as many engines as it can: end one of them first".to_owned();
    assert_eq!(late.told(), Some(AgentTold::NotNow { call: 0, reason }));
    drop(seated);
    served.close(late, None);
    Ok(())
}

#[test]
fn an_agent_that_no_engine_joins_ends_after_ten_silent_seconds() {
    let clock = Ticking::default();
    clock.tick(Duration::from_secs(1));
    let handles = Handles::default();
    let (peers, _kept) = channel();
    let means = AgentMeans {
        clock: Arc::new(clock),
        starter: Box::new(PipedStarter {
            peers,
            program: Program::There,
            departures: Departures::default(),
            gate: open_gate(),
        }),
        reader: Box::new(FakeDevices::default()),
        pricer: Box::new(FakePricer::default()),
        token: TOKEN.to_owned(),
        lying: lying(),
        stays: AgentStay::WhileNeeded,
        spawn: spawning(&handles),
        stop: Arc::new(AtomicBool::new(false)),
        checks: None,
    };
    assert_eq!(serve(means, Vec::new()).map_err(|error| error.kind()), Ok(()));
    joined_all(&handles);
}

#[test]
fn a_loopback_door_gives_the_wires_of_who_connects_and_hangs_up_on_it() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let mut client = TcpStream::connect(address)?;
    client.write_all(b"ping")?;
    let mut wires = LoopbackDoor { listener, greeting_silence: ENGINE_GREETING }.arrived()?()?;
    let mut heard = [0; 4];
    wires.from.greeting().read_exact(&mut heard)?;
    assert_eq!(&heard, b"ping");
    wires.to.write_all(b"pong")?;
    client.read_exact(&mut heard)?;
    assert_eq!(&heard, b"pong");
    (wires.hang_up)();
    assert_eq!(client.read(&mut heard)?, 0);
    Ok(())
}

#[test]
fn a_trusted_door_refuses_a_stranger_in_its_greeting_and_gives_the_wires_of_who_proves_itself() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let mut stranger = TcpStream::connect(&address)?;
    stranger.write_all(b"not a greeting of any kind\n\n")?;
    drop(stranger);
    let client = std::thread::spawn(move || -> io::Result<_> {
        let mut link = joined(&address)?;
        link.write_all(b"ping")?;
        link.flush()?;
        Ok(link)
    });
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let mut door = TrustedDoor { listener, presented: presented()?, clock };
    let unproven = door.arrived()?().map(|_wires| ()).map_err(|error| error.kind());
    assert_eq!(unproven, Err(io::ErrorKind::Other));
    let mut wires = door.arrived()?()?;
    let mut heard = [0; 4];
    wires.from.greeting().read_exact(&mut heard)?;
    assert_eq!(&heard, b"ping");
    assert_eq!(client.join().ok().and_then(Result::ok).map(|_link| ()), Some(()));
    Ok(())
}

#[test]
fn an_engine_that_asks_for_the_end_ends_the_workers_and_hangs_up_on_every_engine() -> io::Result<()> {
    let mut served = served(Program::There);
    let mut first = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(first.told(), Some(AgentTold::Joined { .. })));
    let mut other = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(other.told(), Some(AgentTold::Joined { .. })));
    sought(&mut first);
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    assert_hello_and_load(&mut worker);
    first.ask(&EngineAsk::Uses { model: 8, package: package(2, ModelKind::Reading), beside: None });
    first.ask(&EngineAsk::Sought { models: vec![8] });
    let mut decoder = served.peers.recv().map_err(io::Error::other)?;
    assert_eq!(decoder.order(), Some(WorkerOrder::Hello { version: VERSION }));
    assert!(matches!(decoder.order(), Some(WorkerOrder::Load(_))));
    other.ask(&EngineAsk::End);
    served.assert_returned();
    for peer in [&mut worker, &mut decoder] {
        assert_eq!([peer.order(), peer.order()], [Some(WorkerOrder::Bye), None]);
    }
    until(|| [&first, &other].iter().all(|engine| engine.hung_up.load(Ordering::SeqCst)));
    drop(first);
    drop(decoder);
    served.close(other, Some(worker));
    Ok(())
}

fn open_gate() -> std::sync::Arc<sift_testkit::latch::Latch> {
    let gate = std::sync::Arc::new(sift_testkit::latch::Latch::default());
    gate.release();
    gate
}
