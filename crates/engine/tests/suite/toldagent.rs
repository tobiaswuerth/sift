use std::io::{Read, Write, pipe};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_encode::{Reached, Wires, WorkerFault};
use sift_engine::models::OwnAgent;
use sift_proto::agent::{AgentTold, HostingStands, HostingTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::calls::{AnswerWork, ModelAnswer, ModelCall};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelKind, VERSION};
use sift_testkit::vouched::received;
use sift_tls::link::Link;

use crate::rig::Gate;

const HELD_CALL: &str = "the call was held until the test let it end";
const UNREAD_PAGE: &str = "the told agent reads no page";
const FAR_WRITE: Duration = Duration::from_secs(20);

#[derive(Clone)]
struct Unfitness {
    reason: String,
    announced: bool,
    only: Option<ModelKind>,
}

#[derive(Clone)]
enum Calls {
    Unanswered,
    Unable(Unfitness),
    Held(Arc<Gate>),
    Fetching(ContentHash),
}

struct Telling {
    state: Mutex<MachineState>,
    heard: Mutex<Vec<EngineAsk>>,
    calls: Mutex<Calls>,
    joined: Mutex<usize>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    listening: Mutex<Option<String>>,
    waiting: Mutex<Vec<WaitingCall>>,
    put_off: Mutex<Option<String>>,
    over: AtomicBool,
}

impl Default for Telling {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            heard: Mutex::default(),
            calls: Mutex::new(Calls::Unanswered),
            joined: Mutex::default(),
            threads: Mutex::default(),
            listening: Mutex::default(),
            waiting: Mutex::default(),
            put_off: Mutex::default(),
            over: AtomicBool::new(false),
        }
    }
}

#[derive(Default)]
pub(crate) struct ToldAgent {
    telling: Arc<Telling>,
}

type Answering = Arc<Mutex<Box<dyn Write + Send>>>;

fn answer(to: &Answering, told: &AgentTold) {
    drop(send(&mut *locked(to), told));
}

struct WaitingCall {
    call: u64,
    rows: usize,
    to: Answering,
}

const FILES_COMING: &str = "its files are being fetched to the agent's machine";
pub(crate) const FILES_REASON: &str = FILES_COMING;
pub(crate) const FETCHING: &str =
    "the model's files are being fetched to the agent's machine: its meaning joins the search once they are there";
const VECTOR_WIDTH: u32 = 128;

fn hosting(package: ContentHash, stands: HostingStands, why: &str) -> MachineState {
    let hosted = HostingTold { package, card: None, stands, size: 1, bytes: 1, why: why.to_owned() };
    MachineState { devices: Vec::new(), hostings: vec![hosted] }
}

pub(crate) fn awaiting_room(package: ContentHash, why: &str) -> MachineState {
    hosting(package, HostingStands::Awaited, why)
}

fn vectors(rows: usize) -> AnswerWork {
    let width = usize::try_from(VECTOR_WIDTH).unwrap_or_default();
    let mut one = vec![0.0; width];
    if let Some(first) = one.first_mut() {
        *first = 1.0;
    }
    AnswerWork::Vectors { width: VECTOR_WIDTH, values: one.repeat(rows) }
}

fn answer_rows(to: &Answering, call: u64, rows: usize) {
    answer(to, &AgentTold::Answer(ModelAnswer { id: call, micros: 1, work: vectors(rows) }));
}

fn fetching(telling: &Telling, asked: &ModelCall, to: &Answering) {
    let call = asked.head.id;
    let rows = asked.work.pieces();
    let rows = usize::try_from(rows).unwrap_or_default();
    let mut waiting = locked(&telling.waiting);
    let here = locked(&telling.state).hostings.iter().all(|hosting| hosting.stands == HostingStands::In);
    if here {
        answer_rows(to, call, rows);
    } else if asked.head.search {
        answer(to, &AgentTold::NotNow { call, reason: FETCHING.to_owned() });
    } else {
        waiting.push(WaitingCall { call, rows, to: Arc::clone(to) });
    }
}

fn called(telling: &Arc<Telling>, joined: usize, asked: &ModelCall, to: &Answering) {
    let call = asked.head.id;
    let how = locked(&telling.calls).clone();
    match how {
        Calls::Unanswered | Calls::Unable(Unfitness { only: Some(_), .. }) => {}
        Calls::Fetching(_) => fetching(telling, asked, to),
        Calls::Unable(Unfitness { reason, .. }) => {
            answer(to, &AgentTold::Unable { call, model: asked.head.model, reason });
        }
        Calls::Held(_) if joined > 1 => answer(to, &AgentTold::Refused { call, reason: UNREAD_PAGE.to_owned() }),
        Calls::Held(gate) => {
            let to = Arc::clone(to);
            let later = std::thread::spawn(move || {
                gate.pass();
                answer(&to, &AgentTold::Failed { call, model: 0, reason: HELD_CALL.to_owned() });
            });
            locked(&telling.threads).push(later);
        }
    }
}

fn announce(telling: &Telling, model: u32, kind: ModelKind, to: &Answering) {
    let how = locked(&telling.calls).clone();
    if let Calls::Unable(Unfitness { reason, announced: true, only }) = how
        && only.is_none_or(|only| only == kind)
    {
        answer(to, &AgentTold::Unable { call: 0, model, reason });
    }
}

fn greet(telling: &Telling, to: &Answering) {
    let put_off = locked(&telling.put_off).clone();
    let joined = || AgentTold::Joined { version: VERSION, devices: Vec::new() };
    answer(to, &put_off.map_or_else(joined, |reason| AgentTold::NotNow { call: 0, reason }));
}

pub(crate) fn unable_for(agent: &ToldAgent, kind: ModelKind, reason: &str) {
    let unfit = Unfitness { reason: reason.to_owned(), announced: true, only: Some(kind) };
    *locked(&agent.telling.calls) = Calls::Unable(unfit);
}

pub(crate) fn put_off(agent: &ToldAgent, reason: Option<&str>) {
    *locked(&agent.telling.put_off) = reason.map(str::to_owned);
}

fn answering(telling: &Arc<Telling>, mut from: impl Read, to: &Answering) -> std::io::Result<()> {
    let joined = {
        let mut joined = locked(&telling.joined);
        *joined = joined.saturating_add(1);
        *joined
    };
    while let Some(ask) = receive::<EngineAsk>(&mut from)? {
        locked(&telling.heard).push(ask.clone());
        match ask {
            EngineAsk::Join { .. } => greet(telling, to),
            EngineAsk::Status => {
                let state = locked(&telling.state).clone();
                answer(to, &AgentTold::State(state));
            }
            EngineAsk::Bye => break,
            EngineAsk::Call(asked) => called(telling, joined, &asked, to),
            EngineAsk::Uses { model, package, .. } => announce(telling, model, package.kind, to),
            EngineAsk::Waits(_)
            | EngineAsk::Works { .. }
            | EngineAsk::Sought { .. }
            | EngineAsk::Renew { .. }
            | EngineAsk::Withdraw { .. }
            | EngineAsk::End
            | EngineAsk::Close { .. } => {}
        }
    }
    Ok(())
}

fn greeted(telling: &Arc<Telling>, stream: TcpStream) -> std::io::Result<()> {
    let link = received(stream)?;
    link.settle(None, Some(FAR_WRITE))?;
    let to: Answering = Arc::new(Mutex::new(Box::new(link.clone())));
    answering(telling, link, &to)
}

impl ToldAgent {
    pub(crate) fn tell(&self, state: MachineState) {
        *locked(&self.telling.state) = state;
    }

    pub(crate) fn unable(&self, reason: &str) {
        *locked(&self.telling.calls) =
            Calls::Unable(Unfitness { reason: reason.to_owned(), announced: true, only: None });
    }

    pub(crate) fn unable_once_asked(&self, reason: &str) {
        *locked(&self.telling.calls) =
            Calls::Unable(Unfitness { reason: reason.to_owned(), announced: false, only: None });
    }

    pub(crate) fn fetching(&self, package: ContentHash) {
        *locked(&self.telling.calls) = Calls::Fetching(package);
        self.tell(hosting(package, HostingStands::Fetching, FILES_COMING));
    }

    pub(crate) fn files_are_here(&self) {
        let Calls::Fetching(package) = locked(&self.telling.calls).clone() else { return };
        let mut waiting = locked(&self.telling.waiting);
        self.tell(hosting(package, HostingStands::In, ""));
        for WaitingCall { call, rows, to } in waiting.drain(..) {
            answer_rows(&to, call, rows);
        }
    }

    pub(crate) fn hold_calls(&self, gate: &Arc<Gate>) {
        *locked(&self.telling.calls) = Calls::Held(Arc::clone(gate));
    }

    pub(crate) fn connection(&self, number: usize) -> Vec<EngineAsk> {
        let heard = self.heard();
        let mut joins = heard.split(|ask| matches!(ask, EngineAsk::Join { .. })).skip(number);
        joins.next().map_or_default(<[EngineAsk]>::to_vec)
    }

    pub(crate) fn heard(&self) -> Vec<EngineAsk> {
        locked(&self.telling.heard).clone()
    }

    pub(crate) fn own(&self) -> OwnAgent {
        let telling = Arc::clone(&self.telling);
        Arc::new(move || {
            let broken = |error: std::io::Error| WorkerFault::Ended(error.to_string());
            let (hears, engine_says) = pipe().map_err(broken)?;
            let (engine_hears, says) = pipe().map_err(broken)?;
            let held = Arc::clone(&telling);
            let to: Answering = Arc::new(Mutex::new(Box::new(says)));
            let thread = std::thread::spawn(move || drop(answering(&held, hears, &to)));
            locked(&telling.threads).push(thread);
            let wires = Wires { to: Box::new(engine_says), from: Box::new(engine_hears), hang_up: Box::new(|| {}) };
            Ok(Reached { wires, token: "tok".to_owned() })
        })
    }

    pub(crate) fn listening(&self) -> std::io::Result<String> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?.to_string();
        *locked(&self.telling.listening) = Some(address.clone());
        let telling = Arc::clone(&self.telling);
        let thread = std::thread::spawn(move || {
            let calls = listener.incoming().flatten();
            for stream in calls.take_while(|_| !telling.over.load(Ordering::SeqCst)) {
                drop(greeted(&telling, stream));
            }
        });
        locked(&self.telling.threads).push(thread);
        Ok(address)
    }
}

impl Drop for ToldAgent {
    fn drop(&mut self) {
        self.telling.over.store(true, Ordering::SeqCst);
        let waiting = locked(&self.telling.listening).clone();
        if let Some(address) = waiting {
            drop(TcpStream::connect(address));
        }
        loop {
            let next = locked(&self.telling.threads).pop();
            let Some(thread) = next else { return };
            drop(thread.join());
        }
    }
}
