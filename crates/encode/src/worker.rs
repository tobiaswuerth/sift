use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::formula::Formula;
use sift_model::libraries::ModelRoute;
use sift_model::package::{Package, PackageWords};
use sift_model::reading_folder::ReadingFolder;
use sift_model::tokens::Tokens;
use sift_proto::message::{Message, Model, ModelWork};
use sift_reach::dial::Dialer;
use sift_sched::pool::{Spawn, detach};
use sift_start::{LibraryPath, spawn, spawn_beside};
use sift_tls::duplex::{Hurry, TlsLink};
use sift_tls::mistrust::Mistrust;
use sift_tls::trust::Trusted;

use crate::calls::{self, Greeting, refused};
use crate::ends::{Attended, Behind, Ends, Wires};
use crate::fault::WorkerFault;
use crate::link::{Receipt, SILENT, WorkerPatience};
use crate::role::{Encoder, Forthcoming, Ranker, Running, Submitted, Urgency};

const ONLY_READER: &str =
    "the model reads pages, and one that embeds or ranks is needed here: name the package of such a model";
const UNANSWERED: [ErrorKind; 4] =
    [ErrorKind::ConnectionRefused, ErrorKind::TimedOut, ErrorKind::HostUnreachable, ErrorKind::NetworkUnreachable];
const WORKER_REACH: Duration = Duration::from_secs(5);
const WORKER_GREETING: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    pub runtime: Option<PathBuf>,
    pub route: ModelRoute,
    pub libraries: Option<PathBuf>,
    pub searched: Option<OsString>,
    pub threads: Option<NonZeroU32>,
    pub spare: u64,
}

impl Program {
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self { path, runtime: None, route: ModelRoute::Cpu, libraries: None, searched: None, threads: None, spare: 0 }
    }

    fn arguments(&self, run: WorkerLoad<'_>) -> Vec<OsString> {
        let mut arguments: Vec<OsString> =
            vec!["--package".into(), run.package().as_os_str().to_owned(), "--device".into(), self.route.word().into()];
        let runtime = self.runtime.as_deref().map(|folder| FolderGiven { option: "--runtime", folder });
        let libraries = self.libraries.as_deref().map(|folder| FolderGiven { option: "--libraries", folder });
        for FolderGiven { option, folder } in run.beside().into_iter().chain(runtime).chain(libraries) {
            arguments.extend([option.into(), folder.as_os_str().to_owned()]);
        }
        arguments.extend(self.threads.into_iter().flat_map(|most| ["--threads".into(), most.to_string().into()]));
        if self.spare > 0 {
            arguments.extend(["--spare".into(), self.spare.to_string().into()]);
        }
        arguments
    }

    fn beside(&self) -> Option<LibraryPath<'_>> {
        self.libraries.as_ref().map(|folder| LibraryPath { folder, inherited: self.searched.as_deref() })
    }

    pub(crate) fn launched(&self, run: WorkerLoad<'_>) -> Result<Launched, WorkerFault> {
        let arguments = self.arguments(run);
        let started = self.beside().map_or_else(
            || spawn(&self.path, &arguments, None),
            |searched| spawn_beside(&self.path, &arguments, searched),
        );
        let mut child = started.map_err(|error| unable(&self.path.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let (to, from) = pipes.ok_or_else(|| WorkerFault::Ended(SILENT.to_owned()))?;
        Ok(Launched { wires: Wires { to: Box::new(to), from: Box::new(from) }, child: Box::new(child) })
    }
}

struct FolderGiven<'a> {
    option: &'static str,
    folder: &'a Path,
}

#[derive(Clone, Copy)]
pub(crate) enum WorkerLoad<'a> {
    Alone(&'a Path),
    Reading(&'a ReadingFolder),
}

impl<'a> WorkerLoad<'a> {
    fn package(self) -> &'a Path {
        match self {
            Self::Alone(folder) => folder,
            Self::Reading(model) => model.reader(),
        }
    }

    fn beside(self) -> Vec<FolderGiven<'a>> {
        let Self::Reading(model) = self else { return Vec::new() };
        let layout = FolderGiven { option: "--layout", folder: model.layout() };
        let lines = model.lines().map(|folder| FolderGiven { option: "--lines", folder });
        let describer = model.describer().map(|folder| FolderGiven { option: "--describer", folder });
        std::iter::once(layout).chain(lines).chain(describer).collect()
    }
}

pub(crate) struct Launched {
    pub(crate) wires: Wires,
    pub(crate) child: Box<dyn Attended>,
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
        let Launched { wires, child } = program.launched(WorkerLoad::Alone(folder))?;
        Self::attended(wires, child, package, patience)
    }

    pub fn attended(
        wires: Wires,
        process: Box<dyn Attended>,
        package: &Package,
        patience: &WorkerPatience,
    ) -> Result<Self, WorkerFault> {
        let behind = Behind { child: Some(process), remote: None };
        greeted(Ends::open(wires, behind, patience.clone(), &detach)?, package.as_ref(), "")
    }

    pub fn paired(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        package: &Package,
        token: &str,
        patience: &WorkerPatience,
    ) -> Result<Self, WorkerFault> {
        let ends = Ends::open(Wires { to, from }, Behind::default(), patience.clone(), &detach)?;
        greeted(ends, package.as_ref(), token)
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

    pub fn joined(
        &self,
        package: &impl AsRef<PackageWords>,
        trusted: &Trusted,
        patience: &WorkerPatience,
    ) -> Result<Worker, WorkerFault> {
        self.joined_with(package, trusted, patience, &detach)
    }

    pub fn joined_with(
        &self,
        package: &impl AsRef<PackageWords>,
        trusted: &Trusted,
        patience: &WorkerPatience,
        spawn: Spawn<'_>,
    ) -> Result<Worker, WorkerFault> {
        greeted(self.called(trusted, patience, spawn)?, package.as_ref(), &self.token)
    }

    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    pub(crate) fn called(
        &self,
        trusted: &Trusted,
        patience: &WorkerPatience,
        spawn: Spawn<'_>,
    ) -> Result<Ends, WorkerFault> {
        let refused = |error: std::io::Error| unconnected(&self.address, &error);
        let stream = self.dialer.connected(&self.address, WORKER_REACH).map_err(refused)?;
        stream.set_nodelay(true).map_err(refused)?;
        let deadline = Deadline::within(patience.clock.as_ref(), WORKER_GREETING);
        let hurry = Hurry { clock: Arc::clone(&patience.clock), deadline };
        let link = TlsLink::joined(stream, trusted, &self.address, hurry)
            .map_err(|mistrust| ungreeted(&self.address, &mistrust))?;
        link.settle(None, Some(patience.most)).map_err(refused)?;
        let wires = Wires { to: Box::new(link.clone()), from: Box::new(link.clone()) };
        let behind = Behind { child: None, remote: Some(link) };
        Ends::open(wires, behind, patience.clone(), spawn)
    }
}

fn ungreeted(address: &str, mistrust: &Mistrust) -> WorkerFault {
    let advice = mistrust.advice();
    WorkerFault::Ended(format!("the model worker {address} was not greeted over TLS: {mistrust}{advice}"))
}

fn greeted(ends: Ends, words: &PackageWords, token: &str) -> Result<Worker, WorkerFault> {
    let formula = words.formula().clone();
    let tokens = Tokens::load(words.tokenizer(), formula.longest_row()).map_err(refused)?;
    let model = calls::greet(&ends, &Greeting { model: words.name(), token, allowance: None })?;
    if let ModelWork::Reads(_) = model.work {
        return Err(refused(ONLY_READER));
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

    fn retire(&self, reason: &str) {
        self.ends.link.end(reason.to_owned());
        self.ends.cut();
    }
}

struct Outstanding {
    ends: Arc<Ends>,
    receipt: Receipt,
    urgency: Urgency,
    count: usize,
}

impl Forthcoming<Vec<Vec<f32>>> for Outstanding {
    fn arrived(&self, patience: Duration) -> bool {
        self.receipt.arrived(patience)
    }

    fn finish(self: Box<Self>) -> Result<Vec<Vec<f32>>, WorkerFault> {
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
    WorkerFault::Ended(unreached(named, error))
}

fn unreached(named: &str, error: impl std::fmt::Display) -> String {
    format!("the model worker {named} could not be reached: {error}")
}

fn unconnected(address: &str, error: &std::io::Error) -> WorkerFault {
    if UNANSWERED.contains(&error.kind()) {
        WorkerFault::Unreachable(unreached(address, error))
    } else {
        unable(address, error)
    }
}
