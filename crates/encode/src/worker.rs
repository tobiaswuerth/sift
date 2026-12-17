use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::at;
use sift_model::package::{Package, Recipe};
use sift_model::tokens::Tokens;
use sift_proto::message::{Call, Message, Model, VERSION};
use sift_proto::stream::{receive, send};

use crate::Encoder;

const SILENT: &str = "the model worker ended without an answer: run it by hand to see why";
const REACH: Duration = Duration::from_secs(5);
const ANSWER: Duration = Duration::from_secs(600);

struct Link {
    to: Box<dyn Write + Send>,
    from: Box<dyn Read + Send>,
    child: Option<Child>,
}

pub struct Worker {
    link: Mutex<Link>,
    tokens: Tokens,
    recipe: Recipe,
    model: Model,
    calls: AtomicU64,
}

impl Worker {
    pub fn start(program: &Path, package: &Package) -> Result<Self, String> {
        let mut command = Command::new(program);
        command.arg("--package").arg(&package.folder).stdin(Stdio::piped()).stdout(Stdio::piped());
        command.env("PATH", libraries());
        let mut child = command.spawn().map_err(|error| unable(&program.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let (to, from) = pipes.ok_or(SILENT)?;
        Self::greeted(Link { to: Box::new(to), from: Box::new(from), child: Some(child) }, package, "")
    }

    pub fn joined(address: &str, token: &str, package: &Package) -> Result<Self, String> {
        let refused = |error: std::io::Error| unable(address, &error);
        let mut reached = Err(format!("the worker address {address} names no machine: write host:port"));
        for found in address.to_socket_addrs().map_err(refused)? {
            reached = TcpStream::connect_timeout(&found, REACH).map_err(refused);
            if reached.is_ok() {
                break;
            }
        }
        let stream = reached?;
        stream.set_read_timeout(Some(ANSWER)).map_err(refused)?;
        stream.set_nodelay(true).map_err(refused)?;
        let reading = stream.try_clone().map_err(refused)?;
        Self::greeted(Link { to: Box::new(stream), from: Box::new(reading), child: None }, package, token)
    }

    fn greeted(mut link: Link, package: &Package, token: &str) -> Result<Self, String> {
        let tokens = Tokens::load(&package.tokenizer, package.recipe.most_tokens).map_err(told)?;
        let hello = Message::Hello { version: VERSION, token: token.to_owned() };
        send(&mut link.to, &hello).map_err(told)?;
        let model = match receive(&mut link.from).map_err(told)? {
            Some(Message::Ready(model)) if model.front == package.front => model,
            Some(Message::Ready(_)) => {
                return Err("the worker runs another model than this one: give both the same model folder".to_owned());
            }
            Some(Message::Failed { reason, .. }) => return Err(reason),
            _ => return Err(SILENT.to_owned()),
        };
        Ok(Self { link: Mutex::new(link), tokens, recipe: package.recipe.clone(), model, calls: AtomicU64::new(0) })
    }

    fn asked(&self, message: &Message) -> Result<Message, String> {
        let mut link = locked(&self.link);
        let link = &mut *link;
        send(&mut link.to, message).map_err(told)?;
        Ok(receive(&mut link.from).map_err(told)?.ok_or(SILENT)?)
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
        match self.asked(&Message::Encode { call, rows })? {
            Message::Vectors { width, values, .. } if values.len() == count * at(width) && width > 0 => {
                Ok(values.chunks(at(width)).map(<[f32]>::to_vec).collect())
            }
            Message::Failed { reason, .. } => Err(reason),
            _ => Err("the model worker answered something else than vectors".to_owned()),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut link = locked(&self.link);
        send(&mut link.to, &Message::Bye).ok();
        if let Some(child) = link.child.as_mut() {
            child.wait().ok();
        }
    }
}

fn told(error: impl std::fmt::Display) -> String {
    error.to_string()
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
