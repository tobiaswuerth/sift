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
use sift_proto::stream::{receive, send};
use sift_sched::pool::spawned;

use crate::Encoder;
use crate::answers::{Answers, SILENT};

const REACH: Duration = Duration::from_secs(5);
/// How long a worker told to end is given to end on its own before it is ended.
const LEAVING: Duration = Duration::from_secs(5);

/// The two ends of a link before its greeting, and what ends it: the worker process, or the socket of a remote one.
struct Link {
    to: Box<dyn Write + Send>,
    from: Box<dyn Read + Send>,
    child: Option<Child>,
    socket: Option<TcpStream>,
}

/// A model worker: calls go out as they come and wait for their own answers, so a search's query is sent at once and
/// answered by the worker before any bulk batch still queued there.
pub struct Worker {
    to: Mutex<Box<dyn Write + Send>>,
    answers: Arc<Answers>,
    child: Mutex<Option<Child>>,
    socket: Option<TcpStream>,
    patience: Duration,
    tokens: Tokens,
    recipe: Recipe,
    model: Model,
    calls: AtomicU64,
}

impl Worker {
    /// Starts the worker program for the model of `package`; a call it has not answered within `patience` counts it as
    /// hung, and it is ended.
    pub fn start(program: &Path, package: &Package, patience: Duration) -> Result<Self, String> {
        let mut command = Command::new(program);
        command.arg("--package").arg(&package.folder).stdin(Stdio::piped()).stdout(Stdio::piped());
        command.env("PATH", libraries());
        let mut child = command.spawn().map_err(|error| unable(&program.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let (to, from) = pipes.ok_or(SILENT)?;
        let link = Link { to: Box::new(to), from: Box::new(from), child: Some(child), socket: None };
        Self::greeted(link, package, ("", patience))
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
        // The answers are read without a time limit, as the link may idle between calls; a call waits `patience`.
        stream.set_write_timeout(Some(patience)).map_err(refused)?;
        stream.set_nodelay(true).map_err(refused)?;
        let (reading, socket) = (stream.try_clone().map_err(refused)?, stream.try_clone().map_err(refused)?);
        let link = Link { to: Box::new(stream), from: Box::new(reading), child: None, socket: Some(socket) };
        Self::greeted(link, package, (token, patience))
    }

    fn greeted(mut link: Link, package: &Package, (token, patience): (&str, Duration)) -> Result<Self, String> {
        let greeting = hello(&mut link, package, token);
        let answers = Arc::new(Answers::default());
        let heard = Arc::clone(&answers);
        let Link { to, mut from, mut child, socket } = link;
        let reading = greeting.and_then(|greeted| {
            spawned("sift-model-answers", move || heard.read(&mut from)).map_err(told)?;
            Ok(greeted)
        });
        match reading {
            Ok((tokens, model)) => Ok(Self {
                to: Mutex::new(to),
                answers,
                child: Mutex::new(child),
                socket,
                patience,
                tokens,
                recipe: package.recipe.clone(),
                model,
                calls: AtomicU64::new(1),
            }),
            Err(reason) => {
                // A program that is no worker, or a worker that failed, is ended at once: none is left behind.
                if let Some(child) = child.as_mut() {
                    ended(child);
                }
                Err(reason)
            }
        }
    }

    fn asked(&self, id: u64, message: &Message) -> Result<Message, String> {
        self.answers.asking(id)?;
        let sent = send(&mut **locked(&self.to), message).map_err(told);
        let answer = sent.and_then(|()| self.answers.answer(id, self.patience));
        if answer.is_err() {
            self.end(Duration::ZERO);
        }
        answer
    }

    /// Ends the link: a worker process gets `grace` to end on its own before it is ended; a remote link is shut at once.
    fn end(&self, grace: Duration) {
        if let Some(child) = locked(&self.child).as_mut() {
            self.answers.ended(grace);
            ended(child);
        }
        self.socket.iter().for_each(|socket| socket.shutdown(Shutdown::Both).unwrap_or_default());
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

    fn encode(&self, rows: Vec<Vec<u32>>, urgent: bool) -> Result<Vec<Vec<f32>>, String> {
        let call = Call { id: self.calls.fetch_add(1, Ordering::Relaxed), urgent, budget_ms: 0 };
        let count = rows.len();
        match self.asked(call.id, &Message::Encode { call, rows })? {
            Message::Vectors { width, values, .. } if values.len() == count * at(width) && width > 0 => {
                Ok(values.chunks(at(width)).map(<[f32]>::to_vec).collect())
            }
            Message::Failed { reason, .. } => Err(reason),
            _ => Err("the model worker answered something else than vectors".to_owned()),
        }
    }

    fn broken(&self) -> Option<String> {
        self.answers.broken()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        send(&mut **locked(&self.to), &Message::Bye).ok();
        self.end(LEAVING);
    }
}

fn hello(link: &mut Link, package: &Package, token: &str) -> Result<(Tokens, Model), String> {
    let tokens = Tokens::load(&package.tokenizer, package.recipe.most_tokens).map_err(told)?;
    let hello = Message::Hello { version: VERSION, token: token.to_owned() };
    send(&mut link.to, &hello).map_err(told)?;
    match receive(&mut link.from).map_err(told)? {
        Some(Message::Ready(model)) if model.front == package.front => Ok((tokens, model)),
        Some(Message::Ready(_)) => {
            Err("the worker runs another model than this one: give both the same model folder".to_owned())
        }
        Some(Message::Failed { reason, .. }) => Err(reason),
        _ => Err(SILENT.to_owned()),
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
