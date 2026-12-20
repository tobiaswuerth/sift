use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked, waited};
use sift_core::num::at;
use sift_model::formula::Formula;
use sift_model::package::Package;
use sift_model::tokens::Tokens;
use sift_proto::message::{Message, Model, Ticket, VERSION};
use sift_sched::pool::{Spawn, Task, spawned};

use crate::fault::WorkerFault;
use crate::link::{Limit, Link, SILENT};
use crate::role::{Encoder, Ranker, Running, Urgency};

const WORKER_REACH: Duration = Duration::from_secs(5);
const LEAVING: Duration = Duration::from_secs(5);
const CHILD_NAP: Duration = Duration::from_millis(10);
const CHILD_TRIES: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkerDevice {
    #[default]
    Auto,
    Gpu,
    Cpu,
}

impl WorkerDevice {
    #[must_use]
    pub fn parse(written: &str) -> Option<Self> {
        match written {
            "auto" => Some(Self::Auto),
            "gpu" => Some(Self::Gpu),
            "cpu" => Some(Self::Cpu),
            _ => None,
        }
    }

    #[must_use]
    pub const fn written(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Gpu => "gpu",
            Self::Cpu => "cpu",
        }
    }
}

#[derive(Default)]
struct WriterDone {
    done: Mutex<bool>,
    changed: Condvar,
}

impl WriterDone {
    fn finish(&self) {
        *locked(&self.done) = true;
        self.changed.notify_all();
    }

    fn await_end(&self, most: Duration) {
        let waiting = awaited(&self.changed, locked(&self.done), most, |done| !*done);
        drop(waiting);
    }
}

struct Ends {
    link: Arc<Link>,
    writer: Arc<WriterDone>,
    child: Mutex<Option<Child>>,
    socket: Option<Arc<TcpStream>>,
}

struct LinkStream {
    stream: Arc<TcpStream>,
}

impl Read for LinkStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut stream = self.stream.as_ref();
        stream.read(buf)
    }
}

impl Write for LinkStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut stream = self.stream.as_ref();
        stream.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut stream = self.stream.as_ref();
        stream.flush()
    }
}

impl Ends {
    fn open(
        mut to: Box<dyn Write + Send>,
        mut from: Box<dyn Read + Send>,
        child: Option<Child>,
        socket: Option<Arc<TcpStream>>,
        spawn: Spawn<'_>,
    ) -> Result<Self, WorkerFault> {
        let link = Arc::new(Link::default());
        let ended = Arc::new(WriterDone::default());
        let ends = Self { link: Arc::clone(&link), writer: Arc::clone(&ended), child: Mutex::new(child), socket };
        let writing = Arc::clone(&link);
        let finished = Arc::clone(&ended);
        let runs = move || {
            writing.write(&mut to);
            finished.finish();
        };
        if let Err(error) = spawn("sift-model-calls".to_owned(), Box::new(runs)) {
            let fault = unstarted(&error);
            ended.finish();
            ends.link.end(fault.to_string());
            return Err(fault);
        }
        let answering = Arc::clone(&link);
        let answers = move || answering.read(&mut from);
        if let Err(error) = spawn("sift-model-answers".to_owned(), Box::new(answers)) {
            let fault = unstarted(&error);
            ends.link.end(fault.to_string());
            return Err(fault);
        }
        Ok(ends)
    }

    fn end(&self, grace: Duration) {
        if let Some(child) = locked(&self.child).as_mut() {
            self.link.await_end(grace);
            stop(child);
        }
        self.socket.iter().for_each(|socket| socket.shutdown(Shutdown::Both).unwrap_or_default());
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        if locked(&self.child).is_some() || self.socket.is_none() {
            self.link.close();
        }
        self.end(LEAVING);
        self.link.end(SILENT.to_owned());
        self.writer.await_end(LEAVING);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    pub runtime: Option<PathBuf>,
    pub device: WorkerDevice,
}

pub struct Worker {
    ends: Ends,
    patience: Duration,
    tokens: Tokens,
    formula: Formula,
    model: Model,
    calls: AtomicU64,
}

impl Worker {
    pub fn start(program: &Program, package: &Package, folder: &Path, patience: Duration) -> Result<Self, WorkerFault> {
        let mut arguments: Vec<OsString> =
            vec!["--package".into(), folder.as_os_str().to_owned(), "--device".into(), program.device.written().into()];
        if let Some(runtime) = &program.runtime {
            arguments.extend([OsString::from("--runtime"), runtime.as_os_str().to_owned()]);
        }
        let mut child = sift_start::spawn(&program.path, &arguments, None)
            .map_err(|error| unable(&program.path.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let ended = WorkerFault::Ended(SILENT.to_owned());
        let (to, from) = pipes.ok_or(ended)?;
        let ends = Ends::open(Box::new(to), Box::new(from), Some(child), None, &spawn_default)?;
        greeted(ends, package, "", patience)
    }

    pub fn joined(address: &str, token: &str, package: &Package, patience: Duration) -> Result<Self, WorkerFault> {
        Self::joined_with(address, token, package, patience, &spawn_default)
    }

    pub fn joined_with(
        address: &str,
        token: &str,
        package: &Package,
        patience: Duration,
        spawn: Spawn<'_>,
    ) -> Result<Self, WorkerFault> {
        joined_from(address, token, package, patience, spawn)
    }

    pub fn paired(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        package: &Package,
        token: &str,
        patience: Duration,
    ) -> Result<Self, WorkerFault> {
        let ends = Ends::open(to, from, None, None, &spawn_default)?;
        greeted(ends, package, token, patience)
    }
}

fn joined_from(
    address: &str,
    token: &str,
    package: &Package,
    patience: Duration,
    spawn: Spawn<'_>,
) -> Result<Worker, WorkerFault> {
    let refused = |error: std::io::Error| unable(address, &error);
    let nowhere = format!("the worker address {address} names no machine: write host:port");
    let mut reached = Err(WorkerFault::Unreachable(nowhere));
    for found in address.to_socket_addrs().map_err(refused)? {
        reached = TcpStream::connect_timeout(&found, WORKER_REACH).map_err(refused);
        if reached.is_ok() {
            break;
        }
    }
    let stream = reached?;
    stream.set_write_timeout(Some(patience)).map_err(refused)?;
    stream.set_nodelay(true).map_err(refused)?;
    let shared = Arc::new(stream);
    let to = Box::new(LinkStream { stream: Arc::clone(&shared) });
    let from = Box::new(LinkStream { stream: Arc::clone(&shared) });
    let ends = Ends::open(to, from, None, Some(shared), spawn)?;
    greeted(ends, package, token, patience)
}

fn greeted(ends: Ends, package: &Package, token: &str, patience: Duration) -> Result<Worker, WorkerFault> {
    let formula = package.formula().clone();
    let tokens = Tokens::load(package.tokenizer(), formula.most_tokens).map_err(refused)?;
    let hello = Message::Hello { version: VERSION, token: token.to_owned() };
    let answer = ends.link.call(0, hello, Limit { most: patience, giving_up: false })?;
    let Message::Ready(model) = answer else {
        let reason = if let Message::Failed { reason, .. } = answer { reason } else { SILENT.to_owned() };
        return Err(WorkerFault::Ended(reason));
    };
    if model.front != package.name() {
        return Err(refused("the worker runs another model than this one: give both the same model folder"));
    }
    Ok(Worker { ends, patience, tokens, formula, model, calls: AtomicU64::new(1) })
}

impl Running for Worker {
    fn model(&self) -> &Model {
        &self.model
    }

    fn broken(&self) -> Option<WorkerFault> {
        self.ends.link.broken()
    }
}

impl Encoder for Worker {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        let prompt = if query { &self.formula.query } else { &self.formula.passage };
        self.tokens.ids(&format!("{prompt}{text}")).map_err(refused)
    }

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        let call = numbered(&self.calls, urgency);
        let count = rows.len();
        let answer = asked(self, call.id, Message::Encode { call, rows }, urgency)?;
        if let Message::Failed { reason, .. } = &answer {
            return Err(WorkerFault::Refused(reason.clone()));
        }
        let Message::Vectors { width, values, .. } = &answer else {
            return Err(refused("the model worker answered something else than vectors"));
        };
        if *width > 0 && count.checked_mul(at(*width)) == Some(values.len()) {
            return Ok(values.chunks(at(*width)).map(<[f32]>::to_vec).collect());
        }
        Err(refused("the model worker answered something else than vectors"))
    }
}

impl Ranker for Worker {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault> {
        self.tokens.pair(query, passage).map_err(refused)
    }

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
        let call = numbered(&self.calls, urgency);
        let count = pairs.len();
        let answer = asked(self, call.id, Message::Rank { call, pairs }, urgency)?;
        if let Message::Failed { reason, .. } = &answer {
            return Err(WorkerFault::Refused(reason.clone()));
        }
        let Message::Scores { values, .. } = answer else {
            return Err(refused("the model worker answered something else than scores"));
        };
        if values.len() == count {
            return Ok(values);
        }
        Err(refused("the model worker answered something else than scores"))
    }
}

fn numbered(calls: &AtomicU64, urgency: Urgency) -> Ticket {
    let budget_ms = match urgency {
        Urgency::Bulk => 0,
        Urgency::Within(limit) => u32::try_from(limit.as_millis()).unwrap_or(u32::MAX),
    };
    Ticket { id: calls.fetch_add(1, Ordering::Relaxed), urgent: budget_ms > 0, budget_ms }
}

fn asked(worker: &Worker, id: u64, message: Message, urgency: Urgency) -> Result<Message, WorkerFault> {
    let waiting = match urgency {
        Urgency::Bulk => Limit { most: worker.patience, giving_up: false },
        Urgency::Within(limit) => Limit { most: limit.min(worker.patience), giving_up: true },
    };
    let answer = worker.ends.link.call(id, message, waiting);
    if worker.ends.link.broken().is_some() {
        worker.ends.end(Duration::ZERO);
    }
    answer
}

fn spawn_default(name: String, work: Task) -> std::io::Result<()> {
    let running = spawn_thread(&name, work);
    drop(name);
    running
}

fn spawn_thread(name: &str, work: Task) -> std::io::Result<()> {
    let running = spawned(name, work)?;
    drop(running);
    Ok(())
}

fn stop(child: &mut Child) {
    child.kill().unwrap_or_default();
    for _ in 0..CHILD_TRIES {
        if stopped(child) {
            return;
        }
        nap(CHILD_NAP);
    }
}

fn stopped(child: &mut Child) -> bool {
    child.try_wait().is_ok_and(|done| done.is_some())
}

fn nap(most: Duration) {
    let held = Mutex::new(());
    let changed = Condvar::new();
    let waiting = waited(&changed, locked(&held), most);
    drop(waiting);
}

fn unstarted(error: &std::io::Error) -> WorkerFault {
    WorkerFault::Unreachable(format!("no thread could be started: {error}"))
}

fn unable(named: &str, error: impl std::fmt::Display) -> WorkerFault {
    WorkerFault::Unreachable(format!("the model worker {named} could not be reached: {error}"))
}

fn refused(reason: impl std::fmt::Display) -> WorkerFault {
    WorkerFault::Refused(reason.to_string())
}
