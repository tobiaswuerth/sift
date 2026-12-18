use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::at;
use sift_core::text::told;
use sift_model::package::{Package, Recipe};
use sift_model::tokens::Tokens;
use sift_proto::message::{Call, Message, Model, VERSION};
use sift_sched::pool::{Joined, spawned};

use crate::link::{Link, SILENT};
use crate::{Encoder, Urgency};

const REACH: Duration = Duration::from_secs(5);
/// How long a worker told to end is given to end on its own before it is ended.
const LEAVING: Duration = Duration::from_secs(5);

/// The ends of a link: its writer, and the worker process or the socket of a remote one. Dropping it tells a worker
/// process `Bye` and gives it `LEAVING` to end before it is ended; a remote link is shut, which ends the remote session
/// alike. The writer is joined, as nothing may be sent after; the reader ends when the other side closes, at once for
/// a worker process, which is ended, and as soon as a remote worker closes the shut link.
struct Ends {
    link: Arc<Link>,
    writer: Option<Joined>,
    child: Mutex<Option<Child>>,
    socket: Option<TcpStream>,
}

impl Ends {
    fn open(
        (mut to, mut from): (Box<dyn Write + Send>, Box<dyn Read + Send>),
        child: Option<Child>,
        socket: Option<TcpStream>,
    ) -> Result<Self, String> {
        let link = Arc::new(Link::default());
        let mut ends = Self { link: Arc::clone(&link), writer: None, child: Mutex::new(child), socket };
        let writing = Arc::clone(&link);
        ends.writer = Some(spawned("sift-model-calls", move || writing.write(&mut to)).map_err(told)?);
        spawned("sift-model-answers", move || link.read(&mut from)).map_err(told)?;
        Ok(ends)
    }

    /// Ends the link: a worker process gets `grace` to end on its own before it is ended; a remote link is shut at once.
    fn end(&self, grace: Duration) {
        if let Some(child) = locked(&self.child).as_mut() {
            self.link.ended(grace);
            ended(child);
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

/// A model worker: calls go out as they come and wait for their own answers, so a search's query is sent at once and
/// answered by the worker before any bulk batch still queued there.
pub struct Worker {
    ends: Ends,
    patience: Duration,
    tokens: Tokens,
    recipe: Recipe,
    model: Model,
    calls: AtomicU64,
}

impl Worker {
    /// Starts the worker program for the model of `package`; a call it has not answered within `patience`, the
    /// greeting included, counts it as hung, and it is ended.
    pub fn start(program: &Path, package: &Package, patience: Duration) -> Result<Self, String> {
        let mut command = Command::new(program);
        command.arg("--package").arg(&package.folder).stdin(Stdio::piped()).stdout(Stdio::piped());
        command.env("PATH", libraries());
        let mut child = command.spawn().map_err(|error| unable(&program.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let (to, from) = pipes.ok_or(SILENT)?;
        let ends = Ends::open((Box::new(to), Box::new(from)), Some(child), None)?;
        Self::greeted(ends, package, ("", patience))
    }

    /// Joins a worker that answers on `address`, as `start` does.
    pub fn joined(address: &str, token: &str, package: &Package, patience: Duration) -> Result<Self, String> {
        let refused = |error: std::io::Error| unable(address, &error);
        let mut reached = Err(format!("the worker address {address} names no machine: write host:port"));
        for found in address.to_socket_addrs().map_err(refused)? {
            reached = TcpStream::connect_timeout(&found, REACH).map_err(refused);
            if reached.is_ok() {
                break;
            }
        }
        let stream = reached?;
        // Answers are read without a time limit, as the link may idle between calls; a call waits `patience`.
        stream.set_write_timeout(Some(patience)).map_err(refused)?;
        stream.set_nodelay(true).map_err(refused)?;
        let (reading, socket) = (stream.try_clone().map_err(refused)?, stream.try_clone().map_err(refused)?);
        let ends = Ends::open((Box::new(stream), Box::new(reading)), None, Some(socket))?;
        Self::greeted(ends, package, (token, patience))
    }

    fn greeted(ends: Ends, package: &Package, (token, patience): (&str, Duration)) -> Result<Self, String> {
        let tokens = Tokens::load(&package.tokenizer, package.recipe.most_tokens).map_err(told)?;
        let hello = Message::Hello { version: VERSION, token: token.to_owned() };
        // The link answers the greeting only with `Ready` or a failure.
        let answer = ends.link.call(0, hello, (patience, false))?;
        let Message::Ready(model) = answer else {
            return Err(if let Message::Failed { reason, .. } = answer { reason } else { SILENT.to_owned() });
        };
        if model.front != package.front {
            return Err("the worker runs another model than this one: give both the same model folder".to_owned());
        }
        let recipe = package.recipe.clone();
        Ok(Self { ends, patience, tokens, recipe, model, calls: AtomicU64::new(1) })
    }

    fn asked(&self, id: u64, message: Message, urgency: Urgency) -> Result<Message, String> {
        let waiting = match urgency {
            Urgency::Bulk => (self.patience, false),
            Urgency::Within(limit) => (limit.min(self.patience), true),
        };
        let answer = self.ends.link.call(id, message, waiting);
        if self.ends.link.broken().is_some() {
            self.ends.end(Duration::ZERO);
        }
        answer
    }
}

impl Encoder for Worker {
    fn model(&self) -> &Model {
        &self.model
    }

    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, String> {
        let prompt = if query { &self.recipe.query } else { &self.recipe.passage };
        self.tokens.ids(&format!("{prompt}{text}")).map_err(told)
    }

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, String> {
        let budget_ms = match urgency {
            Urgency::Bulk => 0,
            Urgency::Within(limit) => u32::try_from(limit.as_millis()).unwrap_or(u32::MAX),
        };
        let call = Call { id: self.calls.fetch_add(1, Ordering::Relaxed), urgent: budget_ms > 0, budget_ms };
        let count = rows.len();
        match self.asked(call.id, Message::Encode { call, rows }, urgency)? {
            Message::Vectors { width, values, .. } if values.len() == count * at(width) && width > 0 => {
                Ok(values.chunks(at(width)).map(<[f32]>::to_vec).collect())
            }
            Message::Failed { reason, .. } => Err(reason),
            _ => Err("the model worker answered something else than vectors".to_owned()),
        }
    }

    fn broken(&self) -> Option<String> {
        self.ends.link.broken()
    }
}

/// Ends a worker process, so that neither a hung worker nor a program that is no worker outlives the engine; one that
/// has ended already is only reaped.
fn ended(child: &mut Child) {
    child.kill().ok();
    child.wait().ok();
}

fn unable(named: &str, error: &std::io::Error) -> String {
    format!("the model worker {named} could not be reached: {error}")
}

fn libraries() -> OsString {
    let mut folders: Vec<PathBuf> = Vec::new();
    if let Some(toolkit) = std::env::var_os("CUDA_PATH").map(PathBuf::from) {
        folders.extend([toolkit.join("bin").join("x64"), toolkit.join("bin")]);
    }
    folders.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    std::env::join_paths(folders).unwrap_or_default()
}
