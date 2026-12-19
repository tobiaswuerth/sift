use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::at;
use sift_model::published::{Published, Recipe};
use sift_model::tokens::Tokens;
use sift_proto::message::{Message, Model, Ticket, VERSION};
use sift_sched::pool::{Joined, spawned};

use crate::link::{Limit, Link, SILENT};
use crate::{Encoder, Ranker, Running, Urgency, WorkerFault};

const WORKER_REACH: Duration = Duration::from_secs(5);
const LEAVING: Duration = Duration::from_secs(5);

struct Ends {
    link: Arc<Link>,
    writer: Option<Joined>,
    child: Mutex<Option<Child>>,
    socket: Option<TcpStream>,
}

impl Ends {
    fn open(
        mut to: Box<dyn Write + Send>,
        mut from: Box<dyn Read + Send>,
        child: Option<Child>,
        socket: Option<TcpStream>,
    ) -> Result<Self, WorkerFault> {
        let link = Arc::new(Link::default());
        let mut ends = Self { link: Arc::clone(&link), writer: None, child: Mutex::new(child), socket };
        let writing = Arc::clone(&link);
        let unstarted =
            |error: std::io::Error| WorkerFault::Unreachable(format!("no thread could be started: {error}"));
        ends.writer = Some(spawned("sift-model-calls", move || writing.write(&mut to)).map_err(unstarted)?);
        spawned("sift-model-answers", move || link.read(&mut from)).map_err(unstarted)?;
        Ok(ends)
    }

    fn end(&self, grace: Duration) {
        if let Some(child) = locked(&self.child).as_mut() {
            self.link.await_end(grace);
            kill(child);
        }
        self.socket.iter().for_each(|socket| socket.shutdown(Shutdown::Both).unwrap_or_default());
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        if locked(&self.child).is_some() {
            self.link.close();
        }
        self.end(LEAVING);
        self.writer.take().into_iter().for_each(|writer| drop(writer.join()));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    pub libraries: Option<OsString>,
}

pub struct Worker {
    ends: Ends,
    patience: Duration,
    tokens: Tokens,
    recipe: Recipe,
    model: Model,
    calls: AtomicU64,
}

impl Worker {
    pub fn start(program: &Program, package: &Published, patience: Duration) -> Result<Self, WorkerFault> {
        let mut command = Command::new(&program.path);
        command.arg("--package").arg(&package.folder).stdin(Stdio::piped()).stdout(Stdio::piped());
        if let Some(libraries) = &program.libraries {
            command.env("PATH", libraries);
        }
        let mut child = command.spawn().map_err(|error| unable(&program.path.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let (to, from) = pipes.ok_or_else(|| WorkerFault::Ended(SILENT.to_owned()))?;
        let ends = Ends::open(Box::new(to), Box::new(from), Some(child), None)?;
        Self::greeted(ends, package, "", patience)
    }

    pub fn joined(address: &str, token: &str, package: &Published, patience: Duration) -> Result<Self, WorkerFault> {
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
        let (reading, socket) = (stream.try_clone().map_err(refused)?, stream.try_clone().map_err(refused)?);
        let ends = Ends::open(Box::new(stream), Box::new(reading), None, Some(socket))?;
        Self::greeted(ends, package, token, patience)
    }

    fn greeted(ends: Ends, package: &Published, token: &str, patience: Duration) -> Result<Self, WorkerFault> {
        let tokens = Tokens::load(&package.tokenizer, package.recipe.most_tokens).map_err(refused)?;
        let hello = Message::Hello { version: VERSION, token: token.to_owned() };
        let answer = ends.link.call(0, hello, Limit { most: patience, giving_up: false })?;
        let Message::Ready(model) = answer else {
            let reason = if let Message::Failed { reason, .. } = answer { reason } else { SILENT.to_owned() };
            return Err(WorkerFault::Ended(reason));
        };
        if model.front != package.front {
            return Err(refused("the worker runs another model than this one: give both the same model folder"));
        }
        let recipe = package.recipe.clone();
        Ok(Self { ends, patience, tokens, recipe, model, calls: AtomicU64::new(1) })
    }

    fn numbered(&self, urgency: Urgency) -> Ticket {
        let budget_ms = match urgency {
            Urgency::Bulk => 0,
            Urgency::Within(limit) => u32::try_from(limit.as_millis()).unwrap_or(u32::MAX),
        };
        Ticket { id: self.calls.fetch_add(1, Ordering::Relaxed), urgent: budget_ms > 0, budget_ms }
    }

    fn asked(&self, id: u64, message: Message, urgency: Urgency) -> Result<Message, WorkerFault> {
        let waiting = match urgency {
            Urgency::Bulk => Limit { most: self.patience, giving_up: false },
            Urgency::Within(limit) => Limit { most: limit.min(self.patience), giving_up: true },
        };
        let answer = self.ends.link.call(id, message, waiting);
        if self.ends.link.broken().is_some() {
            self.ends.end(Duration::ZERO);
        }
        answer
    }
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
        let prompt = if query { &self.recipe.query } else { &self.recipe.passage };
        self.tokens.ids(&format!("{prompt}{text}")).map_err(refused)
    }

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        let call = self.numbered(urgency);
        let count = rows.len();
        match self.asked(call.id, Message::Encode { call, rows }, urgency)? {
            Message::Vectors { width, values, .. } if values.len() == count * at(width) && width > 0 => {
                Ok(values.chunks(at(width)).map(<[f32]>::to_vec).collect())
            }
            Message::Failed { reason, .. } => Err(WorkerFault::Refused(reason)),
            _ => Err(refused("the model worker answered something else than vectors")),
        }
    }
}

impl Ranker for Worker {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault> {
        self.tokens.pair(query, passage).map_err(refused)
    }

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
        let call = self.numbered(urgency);
        let count = pairs.len();
        match self.asked(call.id, Message::Rank { call, pairs }, urgency)? {
            Message::Scores { values, .. } if values.len() == count => Ok(values),
            Message::Failed { reason, .. } => Err(WorkerFault::Refused(reason)),
            _ => Err(refused("the model worker answered something else than scores")),
        }
    }
}

fn kill(child: &mut Child) {
    child.kill().ok();
    child.wait().ok();
}

fn unable(named: &str, error: &std::io::Error) -> WorkerFault {
    WorkerFault::Unreachable(format!("the model worker {named} could not be reached: {error}"))
}

fn refused(reason: impl std::fmt::Display) -> WorkerFault {
    WorkerFault::Refused(reason.to_string())
}
