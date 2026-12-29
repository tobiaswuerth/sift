use std::io::{self, PipeReader, PipeWriter, Write, pipe};
use std::net::{TcpListener, TcpStream};
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_agent::greeting::{ENGINE_GREETING, EngineArriving, EngineDoor, EngineWires, Spawning};
use sift_agent::known::WorkerKey;
use sift_agent::listening::{LoopbackDoor, TrustedDoor};
use sift_agent::serving::{AgentMeans, AgentStay, serve};
use sift_agent::workers::{WorkerStarter, WorkerWires};
use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_encode::{AgentPlace, AgentSite, Reached, Wires, WorkerFault};
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::calls::CallHead;
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelKind, VERSION, WorkerOrder};
use sift_store::clock::SystemClock;
use sift_tls::link::PlainLink;

use crate::encoder::Fake;
use crate::latch::Latch;
use crate::machine::{FakeDevices, FakePricer};
use crate::scripted::{OrdersHeard, WorkerScript, converse};
use crate::vouched::{joined, presented};

const KEEPER_PATIENCE: Duration = Duration::from_secs(20);
const LOAD_ON_A_REAL_CLOCK: Duration = Duration::from_secs(4);
const KEEPER_NAME: &str = "the fake agent's own engine";

type Threads = Arc<Mutex<Vec<JoinHandle<()>>>>;

fn join_all(threads: &Threads) {
    loop {
        let next = locked(threads).pop();
        let Some(thread) = next else { return };
        drop(thread.join());
    }
}

#[derive(Clone)]
pub struct FakeWorkers {
    script: Arc<WorkerScript>,
    heard: OrdersHeard,
    threads: Threads,
}

impl FakeWorkers {
    #[must_use]
    pub fn new(script: Arc<WorkerScript>) -> Self {
        Self { script, heard: OrdersHeard::default(), threads: Threads::default() }
    }

    #[must_use]
    pub fn orders(&self) -> Vec<WorkerOrder> {
        locked(&self.heard).clone()
    }

    pub fn join(&self) {
        join_all(&self.threads);
    }
}

fn played(workers: &FakeWorkers, mut heard: PipeReader, mut said: PipeWriter) -> JoinHandle<()> {
    let (script, orders) = (Arc::clone(&workers.script), Arc::clone(&workers.heard));
    std::thread::spawn(move || drop(converse(&script, &orders, &mut heard, &mut said)))
}

impl WorkerStarter for FakeWorkers {
    fn start(&self, _worker: WorkerKey) -> io::Result<WorkerWires> {
        let (heard, to) = pipe()?;
        let (from, said) = pipe()?;
        let thread = played(self, heard, said);
        locked(&self.threads).push(thread);
        Ok(WorkerWires { to: Box::new(to), from: Box::new(from), end: Box::new(|_| {}), worked: Box::new(|| None) })
    }
}

struct StoppingClock {
    system: SystemClock,
    stopped: Arc<Latch>,
}

impl Clock for StoppingClock {
    fn now(&self) -> Moment {
        self.system.now()
    }

    fn rest(&self, span: Duration) {
        self.stopped.closed_after(span);
    }
}

struct CutAnswers {
    to: Box<dyn Write + Send>,
    held: Vec<u8>,
    left: usize,
    hang_up: Arc<dyn Fn() + Send + Sync>,
}

impl Write for CutAnswers {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.held.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if matches!(receive::<AgentTold>(&mut self.held.as_slice()), Ok(Some(AgentTold::Answer(_)))) {
            let Some(left) = self.left.checked_sub(1) else {
                (self.hang_up)();
                return Err(io::Error::from(io::ErrorKind::ConnectionAborted));
            };
            self.left = left;
        }
        self.to.write_all(&self.held)?;
        self.held.clear();
        self.to.flush()
    }
}

fn cut(wires: EngineWires, answers: usize) -> EngineWires {
    let EngineWires { to, from, hang_up, caller } = wires;
    let hang_up: Arc<dyn Fn() + Send + Sync> = Arc::from(hang_up);
    let cutting = CutAnswers { to, held: Vec::new(), left: answers, hang_up: Arc::clone(&hang_up) };
    EngineWires { to: Box::new(cutting), from, hang_up: Box::new(move || hang_up()), caller }
}

struct CutDoor {
    door: Box<dyn EngineDoor>,
    arrivals: u64,
    answers: Option<usize>,
}

impl EngineDoor for CutDoor {
    fn arrived(&mut self) -> io::Result<EngineArriving> {
        let arriving = self.door.arrived()?;
        self.arrivals = self.arrivals.saturating_add(1);
        let first_caller = self.arrivals == 2;
        match self.answers.take_if(|_| first_caller) {
            Some(answers) => Ok(Box::new(move || arriving().map(|wires| cut(wires, answers)))),
            None => Ok(arriving),
        }
    }
}

fn wired(address: &str, over: AgentReach) -> io::Result<Wires> {
    if over == AgentReach::Trusted {
        return Wires::over(joined(address)?, KEEPER_PATIENCE);
    }
    let stream = TcpStream::connect(address)?;
    stream.set_nodelay(true)?;
    Wires::over(PlainLink::over(stream), KEEPER_PATIENCE)
}

fn spawning(threads: &Threads) -> Spawning {
    let threads = Arc::clone(threads);
    Arc::new(move |name, task| {
        let thread = std::thread::Builder::new().name(name).spawn(task)?;
        locked(&threads).push(thread);
        Ok(())
    })
}

fn kept(address: &str, over: AgentReach, token: &str, threads: &Threads) -> io::Result<Box<dyn Fn() + Send + Sync>> {
    let Wires { mut to, mut from, hang_up } = wired(address, over)?;
    let join = EngineAsk::Join { version: VERSION, token: token.to_owned(), engine: KEEPER_NAME.to_owned() };
    send(&mut to, &join)?;
    receive::<AgentTold>(&mut from)?;
    let drain = std::thread::spawn(move || while matches!(receive::<AgentTold>(&mut from), Ok(Some(_))) {});
    locked(threads).push(drain);
    Ok(hang_up)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AgentReach {
    Trusted,
    Plain,
}

struct AgentRaising {
    listener: TcpListener,
    over: AgentReach,
    answers: Option<usize>,
    pricer: FakePricer,
}

pub struct ListensAt {
    pub address: String,
}

pub struct Serving {
    at: ListensAt,
    over: AgentReach,
    token: String,
    workers: FakeWorkers,
    stop: Arc<AtomicBool>,
    stopped: Arc<Latch>,
    threads: Threads,
    keeper: Box<dyn Fn() + Send + Sync>,
}

fn loopback() -> io::Result<TcpListener> {
    TcpListener::bind("127.0.0.1:0")
}

fn door(listener: TcpListener, over: AgentReach) -> io::Result<Box<dyn EngineDoor>> {
    if over == AgentReach::Plain {
        return Ok(Box::new(LoopbackDoor { listener, greeting_silence: ENGINE_GREETING }));
    }
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    Ok(Box::new(TrustedDoor { listener, presented: presented()?, clock }))
}

impl Deref for Serving {
    type Target = ListensAt;

    fn deref(&self) -> &ListensAt {
        &self.at
    }
}

impl AgentRaising {
    fn at(listener: TcpListener, over: AgentReach) -> Self {
        let pricer = FakePricer { load: LOAD_ON_A_REAL_CLOCK, ..FakePricer::default() };
        Self { listener, over, answers: None, pricer }
    }
}

impl Serving {
    pub fn start(token: &str, fake: Fake) -> io::Result<Self> {
        Self::with(token, WorkerScript::new(fake))
    }

    pub fn with(token: &str, script: WorkerScript) -> io::Result<Self> {
        Self::on(loopback()?, token, script)
    }

    pub fn on(listener: TcpListener, token: &str, script: WorkerScript) -> io::Result<Self> {
        raised(AgentRaising::at(listener, AgentReach::Trusted), token, script)
    }

    pub fn local(token: &str, script: WorkerScript) -> io::Result<Self> {
        raised(AgentRaising::at(loopback()?, AgentReach::Plain), token, script)
    }

    pub fn cutting(token: &str, script: WorkerScript, answers: usize) -> io::Result<Self> {
        raised(
            AgentRaising { answers: Some(answers), ..AgentRaising::at(loopback()?, AgentReach::Trusted) },
            token,
            script,
        )
    }

    pub fn resume(&self) {
        self.workers.script.encoder.resume();
    }

    #[must_use]
    pub fn pulse(&self) -> Arc<dyn Clock> {
        Arc::new(SystemClock::default())
    }

    #[must_use]
    pub fn asked(&self) -> Vec<CallHead> {
        let called = |order| if let WorkerOrder::Call(call) = order { Some(call.head) } else { None };
        self.orders().into_iter().filter_map(called).collect()
    }

    #[must_use]
    pub fn orders(&self) -> Vec<WorkerOrder> {
        self.workers.orders()
    }

    #[must_use]
    pub fn site(&self, name: &str) -> AgentSite {
        let (address, over, token) = (self.at.address.clone(), self.over, self.token.clone());
        let join = move || {
            let wires = wired(&address, over).map_err(|error| WorkerFault::Unreachable(error.to_string()))?;
            Ok(Reached { wires, token: token.clone() })
        };
        AgentSite { name: name.to_owned(), place: AgentPlace::Here, join: Box::new(join) }
    }
}

pub fn serving_all_but(kind: ModelKind, why: &str, token: &str, script: WorkerScript) -> io::Result<Serving> {
    let mut raising = AgentRaising::at(loopback()?, AgentReach::Trusted);
    (raising.pricer.refused, raising.pricer.refuses_alone) = (Some(why.to_owned()), Some(kind));
    raised(raising, token, script)
}

#[must_use]
pub fn has_ended(agent: &Serving) -> bool {
    agent.stop.load(Ordering::SeqCst)
}

fn raised(raising: AgentRaising, token: &str, script: WorkerScript) -> io::Result<Serving> {
    let AgentRaising { listener, over, answers, pricer } = raising;
    let address = listener.local_addr()?.to_string();
    let workers = FakeWorkers::new(Arc::new(script));
    let (stop, stopped, threads) = (Arc::new(AtomicBool::new(false)), Arc::new(Latch::default()), Threads::default());
    let clock = StoppingClock { system: SystemClock::default(), stopped: Arc::clone(&stopped) };
    let means = AgentMeans {
        clock: Arc::new(clock),
        starter: Box::new(workers.clone()),
        reader: Box::new(FakeDevices::default()),
        pricer: Box::new(pricer),
        token: token.to_owned(),
        lying: Arc::new(|_caller, package, _files| Some(package)),
        stays: AgentStay::WhileNeeded,
        spawn: spawning(&threads),
        stop: Arc::clone(&stop),
        checks: None,
    };
    let entrance: Box<dyn EngineDoor> = Box::new(CutDoor { door: door(listener, over)?, arrivals: 0, answers });
    let served = std::thread::spawn(move || drop(serve(means, vec![entrance])));
    locked(&threads).push(served);
    let keeper = kept(&address, over, token, &threads)?;
    Ok(Serving { at: ListensAt { address }, over, token: token.to_owned(), workers, stop, stopped, threads, keeper })
}

impl Drop for Serving {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.resume();
        self.stopped.release();
        (self.keeper)();
        drop(wired(&self.at.address, self.over));
        join_all(&self.threads);
        self.workers.join();
    }
}
