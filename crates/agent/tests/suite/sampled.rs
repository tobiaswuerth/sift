use std::io;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use sift_agent::devices::DeviceReader;
use sift_agent::known::DevicesRead;
use sift_core::held::locked;
use sift_proto::agent::{AgentTold, HostingTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{VERSION, WorkerNews, WorkerOrder};
use sift_testkit::clock::until;
use sift_testkit::machine::FakeDevices;

use crate::piped::{Engine, Served, Setting, TOKEN, assert_hello_and_load, package_used, served_as, sought, usual};
use crate::rig::{CPU, GIB, device, loaded};

const PATIENCE: Duration = Duration::from_secs(5);
const SECOND: u64 = 1_000_000_000;
const TOTAL: u64 = 64 * GIB;

struct PausedReader {
    devices: FakeDevices,
    sampled: Sender<()>,
    resume: Receiver<()>,
    unpaused: u32,
}

impl DeviceReader for PausedReader {
    fn first(&mut self) -> DevicesRead {
        self.devices.first()
    }

    fn read(&mut self) -> DevicesRead {
        let read = self.devices.read();
        if self.unpaused > 0 {
            self.unpaused = self.unpaused.saturating_sub(1);
        } else {
            self.sampled.send(()).ok();
            self.resume.recv_timeout(PATIENCE).ok();
        }
        read
    }
}

fn state(engine: &mut Engine) -> io::Result<MachineState> {
    engine.ask(&EngineAsk::Status);
    loop {
        match engine.told() {
            Some(AgentTold::State(state)) => return Ok(state),
            Some(_) => {}
            None => return Err(io::Error::other("the agent hung up")),
        }
    }
}

fn hostings(engine: &mut Engine) -> io::Result<Vec<HostingTold>> {
    Ok(state(engine)?.hostings)
}

struct Paused {
    devices: FakeDevices,
    taken: Receiver<()>,
    resume: Sender<()>,
    served: Served,
}

fn paused_after(unpaused: u32) -> Paused {
    let devices = FakeDevices::default();
    devices.set(vec![device(CPU, TOTAL, TOTAL)]);
    let ((sampled, taken), (resume, resumed)) = (channel(), channel());
    let reader = PausedReader { devices: devices.clone(), sampled, resume: resumed, unpaused };
    let served = served_as(Setting { reader: Some(Box::new(reader)), ..usual() });
    Paused { devices, taken, resume, served }
}

#[test]
fn a_model_that_landed_while_the_devices_were_read_is_weighed_by_the_reading_after_that_one() -> io::Result<()> {
    let gone = |_| io::Error::other("the agent is gone");
    let Paused { devices, taken, resume, served } = paused_after(1);
    served.read_again.send(()).map_err(gone)?;
    taken.recv_timeout(PATIENCE).map_err(io::Error::other)?;
    let mut engine = served.greeted(VERSION, TOKEN)?;
    sought(&mut engine);
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    assert_hello_and_load(&mut worker);
    served.now.store(SECOND, Ordering::SeqCst);
    worker.say(&loaded(1, &package_used()));
    while !matches!(engine.told(), Some(AgentTold::Facts { .. }) | None) {}
    devices.set(vec![device(CPU, TOTAL, TOTAL - GIB)]);
    for _ in 0..2 {
        resume.send(()).map_err(gone)?;
        served.read_again.send(()).map_err(gone)?;
        taken.recv_timeout(PATIENCE).map_err(io::Error::other)?;
    }
    let weighed: Vec<u64> = hostings(&mut engine)?.into_iter().map(|hosting| hosting.bytes).collect();
    assert_eq!(weighed, [GIB]);
    drop(resume);
    served.close(engine, Some(worker));
    Ok(())
}

fn said_of_the_model(engine: &mut Engine) -> io::Result<Vec<String>> {
    Ok(hostings(engine)?.into_iter().map(|hosting| hosting.why).collect())
}

#[test]
fn a_reading_begun_before_the_process_of_a_model_that_left_has_ended_is_passed_over() -> io::Result<()> {
    let gone = |_| io::Error::other("the agent is gone");
    let Paused { devices, taken, resume, served } = paused_after(1);
    served.read_again.send(()).map_err(gone)?;
    taken.recv_timeout(PATIENCE).map_err(io::Error::other)?;
    let next = |free: u64| {
        devices.set(vec![device(CPU, TOTAL, free)]);
        resume.send(()).map_err(gone)?;
        served.read_again.send(()).map_err(gone)?;
        taken.recv_timeout(PATIENCE).map_err(io::Error::other)
    };
    let mut engine = served.greeted(VERSION, TOKEN)?;
    sought(&mut engine);
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    assert_hello_and_load(&mut worker);
    worker.say(&loaded(1, &package_used()));
    while !matches!(engine.told(), Some(AgentTold::Facts { .. }) | None) {}
    next(GIB)?;
    next(10 * GIB)?;
    assert_eq!(worker.order(), Some(WorkerOrder::Unload { model: 1 }));
    served.now.store(SECOND, Ordering::SeqCst);
    worker.say(&WorkerNews::Unloaded { model: 1 });
    until(|| !locked(&served.departures).is_empty());
    served.now.store(2 * SECOND, Ordering::SeqCst);
    next(20 * GIB)?;
    served.now.store(3 * SECOND, Ordering::SeqCst);
    drop(worker);
    served.join_first("sift-agent-worker");
    next(20 * GIB)?;
    let unread = "it is loaded as soon as its turn comes";
    assert_eq!(said_of_the_model(&mut engine)?, [unread]);
    drop(resume);
    served.close(engine, None);
    Ok(())
}

#[test]
fn an_engine_that_asks_before_the_driver_answered_sees_the_processor_and_that_the_cards_are_awaited() -> io::Result<()>
{
    let Paused { taken, resume, served, .. } = paused_after(0);
    taken.recv_timeout(PATIENCE).map_err(io::Error::other)?;
    let mut engine = served.greeted(VERSION, TOKEN)?;
    sought(&mut engine);
    let told = state(&mut engine)?;
    let names: Vec<&str> = told.devices.iter().map(|device| device.name.as_str()).collect();
    assert_eq!(names, ["the processor"]);
    let whys: Vec<&str> = told.hostings.iter().map(|hosting| hosting.why.as_str()).collect();
    assert_eq!(whys, ["the graphics driver has not yet said which cards there are"]);
    resume.send(()).map_err(|_gone| io::Error::other("the agent is gone"))?;
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    assert_hello_and_load(&mut worker);
    drop(resume);
    served.close(engine, Some(worker));
    Ok(())
}
