use std::io::{self, PipeReader, PipeWriter, Write, pipe};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_agent::devices::DeviceReader;
use sift_agent::greeting::{EngineArriving, EngineDoor, EngineWires, FilesNews, PackageLocator, Spawning, Vicinity};
use sift_agent::known::{Pricer, WorkerKey};
use sift_agent::rechecking::ChecksKept;
use sift_agent::serving::{AgentMeans, AgentStay, serve};
use sift_agent::workers::{WorkerLeave, WorkerStarter, WorkerWires};
use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelKind, VERSION, WorkerNews, WorkerOrder};
use sift_testkit::latch::Latch;
use sift_testkit::machine::{FakeDevices, FakePricer};

use crate::links::FakeLink;
use crate::rig::package;

pub(crate) const TOKEN: &str = "amber-token";
pub(crate) const ON_THE_WAY: &str = "on-the-way";
const LONG: Duration = Duration::from_secs(30);

#[derive(Clone, Copy)]
pub(crate) enum Settled {
    Ready,
    Broken,
}

pub(crate) type Handles = Arc<Mutex<Vec<(String, JoinHandle<()>)>>>;

pub(crate) fn spawning(handles: &Handles) -> Spawning {
    let handles = Arc::clone(handles);
    Arc::new(move |name, task| {
        let thread = std::thread::Builder::new().name(name.clone()).spawn(task)?;
        locked(&handles).push((name, thread));
        Ok(())
    })
}

fn spawning_without_one(handles: &Handles, unstarted: Option<&'static str>) -> Spawning {
    let (spawn, refusing) = (spawning(handles), Mutex::new(unstarted));
    Arc::new(move |name, task| {
        if locked(&refusing).take_if(|refused| *refused == name).is_some() {
            return Err(io::Error::other("no thread is free"));
        }
        spawn(name, task)
    })
}

pub(crate) fn joined_all(handles: &Handles) {
    loop {
        let next = locked(handles).pop();
        let Some((_, thread)) = next else { return };
        drop(thread.join());
    }
}

pub(crate) const DOOR_THREAD: &str = "sift-agent-door";
const RECHECK_THREAD: &str = "sift-agent-recheck";

pub(crate) type Departures = Arc<Mutex<Vec<Departure>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Departure {
    Told(u32),
    Ended(u32, WorkerLeave),
}

struct GatedPipe {
    gate: Arc<Latch>,
    to: PipeWriter,
}

impl Write for GatedPipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.gate.closed_after(LONG);
        self.to.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

struct ByeHeard {
    to: GatedPipe,
    held: Vec<u8>,
    group: u32,
    departures: Departures,
}

impl Write for ByeHeard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.held.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let bye = matches!(receive::<WorkerOrder>(&mut self.held.as_slice()), Ok(Some(WorkerOrder::Bye)));
        if bye {
            locked(&self.departures).push(Departure::Told(self.group));
        }
        self.to.write_all(&self.held)?;
        self.held.clear();
        self.to.flush()
    }
}

struct HeldClock {
    now: Arc<AtomicU64>,
    door_rests: Arc<AtomicUsize>,
    reads: Mutex<Receiver<()>>,
}

impl Clock for HeldClock {
    fn now(&self) -> Moment {
        Moment::at(self.now.load(Ordering::SeqCst))
    }

    fn rest(&self, _span: Duration) {
        if std::thread::current().name() == Some(DOOR_THREAD) {
            self.door_rests.fetch_add(1, Ordering::SeqCst);
        } else if std::thread::current().name() == Some(RECHECK_THREAD) {
            std::thread::yield_now();
        } else {
            locked(&self.reads).recv_timeout(LONG).ok();
        }
    }
}

pub(crate) struct Peer {
    orders: PipeReader,
    news: PipeWriter,
}

impl Peer {
    pub(crate) fn order(&mut self) -> Option<WorkerOrder> {
        receive::<WorkerOrder>(&mut self.orders).ok().flatten()
    }

    pub(crate) fn stop_reading(self) -> PipeWriter {
        drop(self.orders);
        self.news
    }

    pub(crate) fn babble(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.news.write_all(bytes)
    }

    pub(crate) fn say(&mut self, news: &WorkerNews) {
        assert_eq!(send(&mut self.news, news).map_err(|error| error.kind()), Ok(()));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Program {
    There,
    Missing,
}

pub(crate) struct PipedStarter {
    pub(crate) gate: Arc<Latch>,
    pub(crate) peers: Sender<Peer>,
    pub(crate) program: Program,
    pub(crate) departures: Departures,
}

impl WorkerStarter for PipedStarter {
    fn start(&self, worker: WorkerKey) -> io::Result<WorkerWires> {
        if self.program == Program::Missing {
            return Err(io::Error::other("no program"));
        }
        let (orders, to) = pipe()?;
        let (from, news) = pipe()?;
        self.peers.send(Peer { orders, news }).map_err(|_gone| io::Error::other("the test is over"))?;
        let (group, departures) = (worker.group.0, Arc::clone(&self.departures));
        let to = GatedPipe { gate: Arc::clone(&self.gate), to };
        let heeded = ByeHeard { to, held: Vec::new(), group, departures: Arc::clone(&departures) };
        let end = move |leave| locked(&departures).push(Departure::Ended(group, leave));
        Ok(WorkerWires { to: Box::new(heeded), from: Box::new(from), end: Box::new(end), worked: Box::new(|| None) })
    }
}

pub(crate) enum Knock {
    Unheard,
    Arrival(EngineArriving),
}

struct PipedDoor {
    knocks: Receiver<Knock>,
}

impl EngineDoor for PipedDoor {
    fn arrived(&mut self) -> io::Result<EngineArriving> {
        match self.knocks.recv().map_err(io::Error::other)? {
            Knock::Unheard => Err(io::Error::other("the door heard no one")),
            Knock::Arrival(arriving) => Ok(arriving),
        }
    }
}

pub(crate) struct Engine {
    pub(crate) asks: PipeWriter,
    pub(crate) told: PipeReader,
    pub(crate) hung_up: Arc<AtomicBool>,
}

impl Engine {
    pub(crate) fn ask(&mut self, ask: &EngineAsk) {
        assert_eq!(send(&mut self.asks, ask).map_err(|error| error.kind()), Ok(()));
    }

    pub(crate) fn told(&mut self) -> Option<AgentTold> {
        receive::<AgentTold>(&mut self.told).ok().flatten()
    }
}

pub(crate) struct Served {
    pub(crate) peers: Receiver<Peer>,
    pub(crate) doorway: Sender<Knock>,
    pub(crate) other_doorway: Sender<Knock>,
    pub(crate) door_rests: Arc<AtomicUsize>,
    pub(crate) now: Arc<AtomicU64>,
    pub(crate) departures: Departures,
    pub(crate) devices: FakeDevices,
    pub(crate) read_again: Sender<()>,
    stop: Arc<AtomicBool>,
    pub(crate) handles: Handles,
    agent: Option<JoinHandle<()>>,
}

pub(crate) fn lying() -> PackageLocator {
    Arc::new(|caller, package, files| match caller {
        Vicinity::Near if package.folder == ON_THE_WAY => {
            files(FilesNews::Coming { package: package.hash, folder: package.folder.clone() });
            Some(package)
        }
        Vicinity::Near => Some(package),
        Vicinity::Far => None,
    })
}

pub(crate) struct Setting {
    pub(crate) program: Program,
    pub(crate) pricer: Box<dyn Pricer>,
    pub(crate) gate: Arc<Latch>,
    pub(crate) stays: AgentStay,
    pub(crate) lying: PackageLocator,
    pub(crate) unstarted: Option<&'static str>,
    pub(crate) reader: Option<Box<dyn DeviceReader>>,
    pub(crate) checks: Option<ChecksKept>,
}

pub(crate) fn usual() -> Setting {
    let gate = Arc::new(Latch::default());
    gate.release();
    Setting {
        program: Program::There,
        pricer: Box::new(FakePricer::default()),
        gate,
        stays: AgentStay::WhileNeeded,
        lying: lying(),
        unstarted: None,
        reader: None,
        checks: None,
    }
}

pub(crate) fn served(program: Program) -> Served {
    served_priced(program, FakePricer::default())
}

pub(crate) fn served_priced(program: Program, pricer: FakePricer) -> Served {
    served_as(Setting { program, pricer: Box::new(pricer), ..usual() })
}

pub(crate) fn served_staying(stays: AgentStay) -> Served {
    served_as(Setting { stays, ..usual() })
}

pub(crate) fn served_gated(pricer: FakePricer) -> (Served, Arc<Latch>) {
    let gate = Arc::new(Latch::default());
    (served_as(Setting { pricer: Box::new(pricer), gate: Arc::clone(&gate), ..usual() }), gate)
}

pub(crate) fn served_as(setting: Setting) -> Served {
    let Setting { program, pricer, gate, stays, lying, unstarted, reader, checks } = setting;
    let (doorway, knocks) = channel();
    let (other_doorway, other_knocks) = channel();
    let (peers_out, peers) = channel();
    let (read_again, reads) = channel();
    let (stop, handles) = (Arc::new(AtomicBool::new(false)), Handles::default());
    let (door_rests, now) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicU64::new(0)));
    let clock = HeldClock { now: Arc::clone(&now), door_rests: Arc::clone(&door_rests), reads: Mutex::new(reads) };
    let (departures, devices) = (Departures::default(), FakeDevices::default());
    let means = AgentMeans {
        clock: Arc::new(clock),
        starter: Box::new(PipedStarter { peers: peers_out, program, departures: Arc::clone(&departures), gate }),
        reader: reader.unwrap_or_else(|| Box::new(devices.clone())),
        pricer,
        token: TOKEN.to_owned(),
        lying,
        stays,
        spawn: spawning_without_one(&handles, unstarted),
        stop: Arc::clone(&stop),
        checks,
    };
    let door: Box<dyn EngineDoor> = Box::new(PipedDoor { knocks });
    let other: Box<dyn EngineDoor> = Box::new(PipedDoor { knocks: other_knocks });
    let agent = std::thread::spawn(move || drop(serve(means, vec![door, other])));
    Served {
        peers,
        doorway,
        other_doorway,
        door_rests,
        now,
        departures,
        devices,
        read_again,
        stop,
        handles,
        agent: Some(agent),
    }
}

impl Served {
    pub(crate) fn connect(&self, settled: Settled) -> io::Result<Engine> {
        self.connect_from(settled, Vicinity::Near)
    }

    pub(crate) fn connect_from(&self, settled: Settled, caller: Vicinity) -> io::Result<Engine> {
        let (from, asks) = pipe()?;
        let (told, to) = pipe()?;
        let hung_up = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&hung_up);
        let cut = Box::new(move || flag.store(true, Ordering::SeqCst));
        let wires = EngineWires {
            to: Box::new(to),
            from: Box::new(FakeLink { from: Box::new(from), settled }),
            hang_up: cut,
            caller,
        };
        self.doorway
            .send(Knock::Arrival(Box::new(move || Ok(wires))))
            .map_err(|_gone| io::Error::other("the agent is gone"))?;
        Ok(Engine { asks, told, hung_up })
    }

    pub(crate) fn greeted(&self, version: u32, token: &str) -> io::Result<Engine> {
        let mut engine = self.connect(Settled::Ready)?;
        engine.ask(&EngineAsk::Join { version, token: token.to_owned(), engine: "the test".to_owned() });
        Ok(engine)
    }

    pub(crate) fn close(mut self, engine: Engine, worker: Option<Peer>) {
        self.stop.store(true, Ordering::SeqCst);
        let waker = self.greeted(VERSION, TOKEN).ok();
        drop((engine.asks, waker));
        if let Some(agent) = self.agent.take() {
            drop(agent.join());
        }
        drop((self.read_again, self.doorway, self.other_doorway, self.peers, worker));
        joined_all(&self.handles);
    }

    pub(crate) fn assert_returned(&mut self) {
        assert_eq!(self.agent.take().map(|agent| agent.join().ok()), Some(Some(())));
    }

    pub(crate) fn join_first(&self, named: &str) {
        let mut handles = locked(&self.handles);
        let at = handles.iter().position(|(name, _)| name == named);
        let Some(at) = at else { return };
        let (_, thread) = handles.remove(at);
        drop(handles);
        drop(thread.join());
    }
}

pub(crate) fn package_used() -> PackageAt {
    package(1, ModelKind::Embedding)
}

pub(crate) fn assert_hello_and_load(peer: &mut Peer) {
    assert_eq!(peer.order(), Some(WorkerOrder::Hello { version: VERSION }));
    assert!(matches!(peer.order(), Some(WorkerOrder::Load(load)) if load.model == 1));
}

pub(crate) fn sought(engine: &mut Engine) {
    engine.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    engine.ask(&EngineAsk::Sought { models: vec![7] });
}
