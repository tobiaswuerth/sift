use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use sift_model::formula::Formula;
use sift_model::package::Package;
use sift_model::tokens::Tokens;
use sift_proto::message::{Message, Model, VERSION};
use sift_sched::pool::{Spawn, Task, spawned};

use crate::calls::{self, refused};
use crate::ends::{Ends, LinkStream};
use crate::fault::WorkerFault;
use crate::link::{Limit, Receipt, SILENT};
use crate::role::{Encoder, Forthcoming, Ranker, Running, Submitted, Urgency, Vectored};

const WORKER_REACH: Duration = Duration::from_secs(5);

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    pub runtime: Option<PathBuf>,
    pub device: WorkerDevice,
}

pub struct Worker {
    ends: Arc<Ends>,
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
    let answer = ends.link.ask(0, hello)?.answer(Limit { most: patience, giving_up: false })?;
    let Message::Ready(model) = answer else {
        let reason = if let Message::Failed { reason, .. } = answer { reason } else { SILENT.to_owned() };
        return Err(WorkerFault::Ended(reason));
    };
    if model.front != package.name() {
        return Err(refused("the worker runs another model than this one: give both the same model folder"));
    }
    Ok(Worker { ends: Arc::new(ends), patience, tokens, formula, model, calls: AtomicU64::new(1) })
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

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let call = calls::numbered(&self.calls, urgency);
        let count = rows.len();
        let receipt = calls::send_request(&self.ends, call.id, Message::Encode { call, rows })?;
        let (ends, patience) = (Arc::clone(&self.ends), self.patience);
        Ok(Submitted::forthcoming(Outstanding { ends, receipt, patience, urgency, count }))
    }
}

struct Outstanding {
    ends: Arc<Ends>,
    receipt: Receipt,
    patience: Duration,
    urgency: Urgency,
    count: usize,
}

impl Forthcoming for Outstanding {
    fn arrived(&self, patience: Duration) -> bool {
        self.receipt.arrived(patience)
    }

    fn finish(self: Box<Self>) -> Vectored {
        let answer = calls::receive_answer(&self.ends, self.receipt, self.patience, self.urgency)?;
        calls::decoded(&answer, self.count)
    }
}

impl Ranker for Worker {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault> {
        self.tokens.pair(query, passage).map_err(refused)
    }

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
        let call = calls::numbered(&self.calls, urgency);
        let count = pairs.len();
        let receipt = calls::send_request(&self.ends, call.id, Message::Rank { call, pairs })?;
        let answer = calls::receive_answer(&self.ends, receipt, self.patience, urgency)?;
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

fn unable(named: &str, error: impl std::fmt::Display) -> WorkerFault {
    WorkerFault::Unreachable(format!("the model worker {named} could not be reached: {error}"))
}
