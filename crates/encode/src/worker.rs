use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use sift_model::formula::Formula;
use sift_model::libraries::ModelRoute;
use sift_model::package::Package;
use sift_model::tokens::Tokens;
use sift_proto::message::{Message, Model, VERSION};
use sift_reach::dial::Dialer;
use sift_sched::pool::{Spawn, detach};
use sift_start::{LibraryPath, spawn, spawn_beside};

use crate::calls::{self, refused};
use crate::ends::{Attended, Behind, Ends, LinkStream, Wires};
use crate::fault::WorkerFault;
use crate::link::{Limit, Receipt, SILENT, WorkerPatience};
use crate::role::{Encoder, Forthcoming, Ranker, Running, Submitted, Urgency, Vectored};

const WORKER_REACH: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    pub runtime: Option<PathBuf>,
    pub route: ModelRoute,
    pub libraries: Option<PathBuf>,
    pub searched: Option<OsString>,
}

impl Program {
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self { path, runtime: None, route: ModelRoute::Cpu, libraries: None, searched: None }
    }

    fn arguments(&self, folder: &Path) -> Vec<OsString> {
        let mut arguments: Vec<OsString> =
            vec!["--package".into(), folder.as_os_str().to_owned(), "--device".into(), self.route.word().into()];
        if let Some(runtime) = &self.runtime {
            arguments.extend([OsString::from("--runtime"), runtime.as_os_str().to_owned()]);
        }
        if let Some(libraries) = &self.libraries {
            arguments.extend([OsString::from("--libraries"), libraries.as_os_str().to_owned()]);
        }
        arguments
    }

    fn beside(&self) -> Option<LibraryPath<'_>> {
        self.libraries.as_ref().map(|folder| LibraryPath { folder, inherited: self.searched.as_deref() })
    }
}

pub struct Worker {
    ends: Arc<Ends>,
    tokens: Tokens,
    formula: Formula,
    model: Model,
    calls: AtomicU64,
}

impl Worker {
    pub fn start(
        program: &Program,
        package: &Package,
        folder: &Path,
        patience: &WorkerPatience,
    ) -> Result<Self, WorkerFault> {
        let arguments = program.arguments(folder);
        let started = program.beside().map_or_else(
            || spawn(&program.path, &arguments, None),
            |searched| spawn_beside(&program.path, &arguments, searched),
        );
        let mut child = started.map_err(|error| unable(&program.path.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let ended = WorkerFault::Ended(SILENT.to_owned());
        let (to, from) = pipes.ok_or(ended)?;
        let wires = Wires { to: Box::new(to), from: Box::new(from) };
        Self::attended(wires, Box::new(child), package, patience)
    }

    pub fn attended(
        wires: Wires,
        process: Box<dyn Attended>,
        package: &Package,
        patience: &WorkerPatience,
    ) -> Result<Self, WorkerFault> {
        let behind = Behind { child: Some(process), socket: None };
        greeted(Ends::open(wires, behind, patience.clone(), &detach)?, package, "")
    }

    pub fn paired(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        package: &Package,
        token: &str,
        patience: &WorkerPatience,
    ) -> Result<Self, WorkerFault> {
        let ends = Ends::open(Wires { to, from }, Behind::default(), patience.clone(), &detach)?;
        greeted(ends, package, token)
    }
}

pub struct RemoteWorker {
    address: String,
    token: String,
    dialer: Dialer,
}

impl RemoteWorker {
    #[must_use]
    pub fn new(address: &str, token: &str) -> Self {
        Self::through(Dialer::default(), address, token)
    }

    #[must_use]
    pub fn through(dialer: Dialer, address: &str, token: &str) -> Self {
        Self { address: address.to_owned(), token: token.to_owned(), dialer }
    }

    pub fn joined(&self, package: &Package, patience: &WorkerPatience) -> Result<Worker, WorkerFault> {
        self.joined_with(package, patience, &detach)
    }

    pub fn joined_with(
        &self,
        package: &Package,
        patience: &WorkerPatience,
        spawn: Spawn<'_>,
    ) -> Result<Worker, WorkerFault> {
        let refused = |error: std::io::Error| unable(&self.address, &error);
        let stream = self.dialer.connected(&self.address, WORKER_REACH).map_err(refused)?;
        stream.set_write_timeout(Some(patience.most)).map_err(refused)?;
        stream.set_nodelay(true).map_err(refused)?;
        let shared = Arc::new(stream);
        let to = Box::new(LinkStream { stream: Arc::clone(&shared) });
        let from = Box::new(LinkStream { stream: Arc::clone(&shared) });
        let behind = Behind { child: None, socket: Some(shared) };
        greeted(Ends::open(Wires { to, from }, behind, patience.clone(), spawn)?, package, &self.token)
    }
}

fn greeted(ends: Ends, package: &Package, token: &str) -> Result<Worker, WorkerFault> {
    let formula = package.formula().clone();
    let tokens = Tokens::load(package.tokenizer(), formula.most_tokens).map_err(refused)?;
    let hello = Message::Hello { version: VERSION, token: token.to_owned() };
    let answer = ends.link.ask(0, hello)?.answer(Limit { most: ends.link.patience(), giving_up: false })?;
    let Message::Ready(model) = answer else {
        let reason = if let Message::Failed { reason, .. } = answer { reason } else { SILENT.to_owned() };
        return Err(WorkerFault::Ended(reason));
    };
    if model.front != package.name() {
        return Err(refused("the worker runs another model than this one: give both the same model folder"));
    }
    Ok(Worker { ends: Arc::new(ends), tokens, formula, model, calls: AtomicU64::new(1) })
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
        Ok(Submitted::forthcoming(Outstanding { ends: Arc::clone(&self.ends), receipt, urgency, count }))
    }
}

struct Outstanding {
    ends: Arc<Ends>,
    receipt: Receipt,
    urgency: Urgency,
    count: usize,
}

impl Forthcoming for Outstanding {
    fn arrived(&self, patience: Duration) -> bool {
        self.receipt.arrived(patience)
    }

    fn finish(self: Box<Self>) -> Vectored {
        let answer = calls::receive_answer(&self.ends, self.receipt, self.urgency)?;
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
        let answer = calls::receive_answer(&self.ends, receipt, urgency)?;
        calls::scored(answer, count)
    }
}

fn unable(named: &str, error: impl std::fmt::Display) -> WorkerFault {
    WorkerFault::Unreachable(format!("the model worker {named} could not be reached: {error}"))
}
