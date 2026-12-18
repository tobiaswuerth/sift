use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::text::told;
use sift_core::time::{Deadline, Moment};
use sift_encode::Encoder;
use sift_encode::worker::Worker;
use sift_index::collection::Collection;
use sift_index::scan::covered;
use sift_model::package::Package;
use sift_sched::pool::{Pool, alongside};
use sift_search::answer::{Answer, Encoding, Request, Scope};
use sift_search::fields::fields;
use sift_search::read::read;
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::lock::Lock;

use crate::call::{Call, MOST_POINTERS, Reading, Searched, Syncing};
use crate::door;
use crate::halt::Halt;
use crate::home::{Config, Home, Source, named};
use crate::jobs::{Jobs, Order};
use crate::json::replies;
use crate::models::{Models, Start};
use crate::remote::{self, Remotes, read_remote, remote_described};
use crate::reply::{Described, Detail, Documents, Reply, Status, Synced};

const LOADING: Duration = Duration::from_secs(600);
const UNENCODED: &str = "no passage is encoded yet: sync to encode them";
const SLACK: Duration = Duration::from_secs(2);
const TRANSIT: Duration = Duration::from_millis(50);
const RETRY: Duration = Duration::from_secs(30);
/// How long a model worker may take to answer one call before it counts as hung and is started anew.
const ANSWER: Duration = Duration::from_mins(10);

#[derive(Clone)]
pub struct Options {
    pub program: PathBuf,
    pub deadline: Duration,
    pub patience: Duration,
    pub threads: usize,
}

struct Local {
    collection: Arc<Collection>,
    _lock: Lock,
}

struct Held {
    bytes: Vec<u8>,
    config: Config,
    local: BTreeMap<String, Result<Arc<Local>, String>>,
    models: Arc<Models>,
    tried: Moment,
}

struct Scoped {
    scopes: Vec<Scope>,
    remotes: Remotes,
    broken: Vec<(String, String)>,
}

pub struct Engine {
    home: Home,
    options: Options,
    pool: Arc<Pool>,
    jobs: Arc<Jobs>,
    held: Mutex<Arc<Held>>,
    /// Asked to stop by a call when `sift serve` runs this engine.
    pub halt: Halt,
    _lock: Lock,
}

impl Engine {
    pub fn open(home: Home, options: Options) -> Result<Self, Failure> {
        refusing(&home, home.read())?;
        let lock = Lock::hold(&home.folder)?;
        let (config, bytes) = refusing(&home, home.read())?;
        for stored in refusing(&home, home.stores())? {
            // Only stores sift names are erased: an entry of any other name is no store of a collection.
            if named(&stored).is_ok() && !matches!(config.collections.get(&stored), Some(Source::Folder(_))) {
                refusing(&home, home.erase(&stored))?;
            }
        }
        let pool = refusing(&home, Pool::start(options.threads, Arc::clone(&home.clock)))?;
        let held = built(&home, &options, (config, bytes), None);
        let held = Mutex::new(Arc::new(held));
        Ok(Self { home, options, pool: Arc::new(pool), jobs: Arc::default(), held, halt: Halt::default(), _lock: lock })
    }

    #[must_use]
    pub const fn home(&self) -> &Home {
        &self.home
    }

    pub fn config(&self) -> Result<Config, String> {
        Ok(self.held()?.config.clone())
    }

    pub fn call(&self, call: &Call) -> Result<Reply, String> {
        match call {
            Call::Search(searched) => self.search(searched).map(Reply::Answer),
            Call::Read(reading) => self.read(reading).map(Reply::Documents),
            Call::Collections => self.collections().map(Reply::Collections),
            Call::Sync(syncing) => self.sync(syncing).map(Reply::Synced),
            Call::Status => self.status().map(|status| Reply::Status(Box::new(status))),
            Call::Stop => self.halt.ask().map(|()| Reply::Stopping),
        }
    }

    fn held(&self) -> Result<Arc<Held>, String> {
        let read = self.home.read()?;
        let mut current = locked(&self.held);
        let broken = current.local.values().any(Result::is_err);
        if current.bytes != read.1 || broken && self.home.clock.now().since(current.tried) >= RETRY {
            *current = Arc::new(built(&self.home, &self.options, read, Some(&current)));
        }
        Ok(Arc::clone(&current))
    }

    fn search(&self, searched: &Searched) -> Result<Answer, String> {
        let held = self.held()?;
        let Scoped { scopes, remotes, broken } = held.scoped(&searched.collections)?;
        if scopes.is_empty() && remotes.is_empty() && broken.is_empty() {
            return Err("there is no collection yet: add one with `sift add NAME FOLDER`".to_owned());
        }
        let span = searched.deadline.unwrap_or(self.options.deadline);
        let vectored = scopes.iter().flat_map(|scope| scope.collection.snapshot().parts().to_vec());
        let encoder = if vectored.into_iter().any(|part| !part.vectors.is_empty()) {
            Some(held.models.encoder(self.options.patience))
        } else {
            held.models.set().then(|| Err(UNENCODED.to_owned()))
        };
        let deadline = Deadline::within(self.home.clock.as_ref(), span);
        let request =
            Request { queries: searched.queries.clone(), size: searched.size, filter: searched.filter.clone() };
        let calls: Vec<_> = remotes
            .iter()
            .map(|(_, remote)| {
                let inner = span.saturating_sub(span / 5);
                let call = Call::Search(Searched {
                    collections: vec![remote.collection.clone()],
                    deadline: Some(inner),
                    ..searched.clone()
                });
                move || remote::called(remote, &call, (span + TRANSIT, self.home.clock.as_ref()))
            })
            .collect();
        let meaning = match &encoder {
            None => Encoding::Off,
            Some(Err(why)) => Encoding::Unready(why),
            Some(Ok(encoder)) => Encoding::Ready(encoder),
        };
        let (called, local) =
            alongside(calls, || (!scopes.is_empty()).then(|| search(&self.pool, &scopes, &request, deadline, meaning)));
        let mut answers = Vec::new();
        if let Some(local) = local {
            answers.push(local.map_err(told)?);
        }
        for ((name, remote), called) in remotes.iter().zip(called) {
            answers.push(remote::answered(name, remote, called));
        }
        let mut merged = remote::merged(answers, searched.size);
        let notes = broken.iter().map(|(name, reason)| format!("{name} was left out: {reason}"));
        let notes: Vec<String> = notes.chain(merged.partial.take()).collect();
        merged.partial = (!notes.is_empty()).then(|| notes.join("; "));
        Ok(merged)
    }

    fn read(&self, reading: &Reading) -> Result<Documents, String> {
        if reading.pointers.is_empty() || reading.pointers.len() > MOST_POINTERS {
            return Err(format!("give between 1 and {MOST_POINTERS} pointers, not {}", reading.pointers.len()));
        }
        let held = self.held()?;
        let Scoped { scopes, remotes, broken } = held.scoped(&[])?;
        let deadline = Deadline::within(self.home.clock.as_ref(), self.options.deadline);
        let mut documents = Documents::default();
        let mut budget = reading.size;
        for pointer in &reading.pointers {
            if budget == 0 {
                documents.left_out.push(pointer.clone());
                continue;
            }
            let distant = remotes.iter().find_map(|(name, remote)| Some((name, remote, within(pointer, name)?)));
            let fault =
                broken.iter().find(|(name, _)| within(pointer, name).is_some()).map(|(_, reason)| reason.clone());
            let lines = match (distant, fault) {
                (_, Some(reason)) => Err(reason),
                (Some((name, remote, rest)), None) => read_remote(
                    (name, remote),
                    rest,
                    (&reading.shape, budget),
                    (self.options.deadline, self.home.clock.as_ref()),
                ),
                (None, None) => read(&scopes, pointer, (&reading.shape, budget), deadline).map_err(told),
            };
            match lines {
                Ok(lines) => {
                    budget = budget.saturating_sub(lines.at.len() + lines.text.len());
                    documents.read.push(lines);
                }
                Err(reason) => documents.failed.push((pointer.clone(), reason)),
            }
        }
        Ok(documents)
    }

    fn collections(&self) -> Result<Vec<Described>, String> {
        let held = self.held()?;
        let Scoped { scopes, remotes, broken } = held.scoped(&[])?;
        let mut listed: Vec<Described> = scopes.iter().map(|scope| described(&self.jobs, &held, scope)).collect();
        listed.extend(remote_described(&remotes, (self.options.deadline + SLACK, self.home.clock.as_ref())));
        listed.extend(broken.iter().map(|(name, reason)| faulty(&held, name, reason)));
        listed.sort_by(|one, other| one.name.cmp(&other.name));
        Ok(listed)
    }

    fn sync(&self, syncing: &Syncing) -> Result<Vec<Synced>, String> {
        let held = self.held()?;
        let Scoped { scopes, remotes, broken } = held.scoped(&syncing.collections)?;
        let mut rounds = Vec::new();
        for scope in &scopes {
            let Some(folder) = held.config.collections.get(&scope.name).and_then(Source::folder) else { continue };
            let models = Arc::clone(&held.models);
            let (collection, folder, pool) = (Arc::clone(&scope.collection), folder.to_owned(), Arc::clone(&self.pool));
            let round = self.jobs.start(Order { name: scope.name.clone(), collection, folder, pool, models })?;
            rounds.push((scope.name.clone(), round));
        }
        let calls: Vec<_> = remotes
            .iter()
            .map(|(_, remote)| {
                let call = Call::Sync(Syncing { collections: vec![remote.collection.clone()], ..syncing.clone() });
                move || remote::called(remote, &call, (syncing.patience + SLACK, self.home.clock.as_ref()))
            })
            .collect();
        let clock = Arc::clone(&self.home.clock);
        let now = move || clock.now();
        let (called, mut synced) = alongside(calls, || self.jobs.wait(&rounds, syncing.wait, syncing.patience, &now));
        synced.extend(broken.iter().map(|(name, reason)| failed(name, reason)));
        for ((name, remote), called) in remotes.iter().zip(called) {
            let decoded = remote::settled(called).and_then(|body| replies::synced(&body));
            synced.push(match decoded.map(|found| found.into_iter().find(|synced| synced.name == remote.collection)) {
                Ok(Some(found)) => Synced { name: name.clone(), ..found },
                Ok(None) => failed(name, "the remote engine did not report it"),
                Err(reason) => failed(name, &reason),
            });
        }
        Ok(synced)
    }

    fn status(&self) -> Result<Status, String> {
        let held = self.held()?;
        let Scoped { scopes, remotes, broken } = held.scoped(&[])?;
        let mut collections = Vec::new();
        for scope in &scopes {
            let snapshot = scope.collection.snapshot();
            let manifest = snapshot.manifest();
            let (stages, last) = self.jobs.last(&scope.name);
            collections.push(Detail {
                described: described(&self.jobs, &held, scope),
                manifest: manifest.number,
                segments: u64::try_from(snapshot.parts().len()).unwrap_or(u64::MAX),
                dead: snapshot.parts().iter().map(|part| u64::from(part.dead.count())).sum(),
                encoder: manifest.encoder.map(|key| key.to_string()),
                stages,
                last,
            });
        }
        Ok(Status {
            home: self.home.folder.to_string_lossy().into_owned(),
            model: held.models.described(),
            door: door::found(&self.home).map(|door| door.address),
            collections,
            remote: remote_described(&remotes, (self.options.deadline + SLACK, self.home.clock.as_ref())),
            broken: broken.iter().map(|(name, reason)| faulty(&held, name, reason)).collect(),
        })
    }
}

impl Held {
    fn scoped(&self, names: &[String]) -> Result<Scoped, String> {
        if let Some(unknown) = names.iter().find(|name| !self.config.collections.contains_key(*name)) {
            let known: Vec<&str> = self.config.collections.keys().map(String::as_str).collect();
            return Err(if known.is_empty() {
                "there is no collection yet: add one with `sift add NAME FOLDER`".to_owned()
            } else {
                format!("there is no collection `{unknown}`: the collections are {}", known.join(", "))
            });
        }
        let mut scoped = Scoped { scopes: Vec::new(), remotes: Vec::new(), broken: Vec::new() };
        let chosen = |name: &&String| names.is_empty() || names.contains(name);
        for (name, local) in self.local.iter().filter(|(name, _)| chosen(name)) {
            match local {
                Ok(local) => {
                    scoped.scopes.push(Scope { name: name.clone(), collection: Arc::clone(&local.collection) });
                }
                Err(reason) => scoped.broken.push((name.clone(), reason.clone())),
            }
        }
        for (name, source) in self.config.collections.iter().filter(|(name, _)| chosen(name)) {
            if let Source::Remote(remote) = source {
                scoped.remotes.push((name.clone(), remote.clone()));
            }
        }
        Ok(scoped)
    }
}

/// A failure of the home as the refusal to open it.
fn refusing<T>(home: &Home, outcome: Result<T, impl std::fmt::Display>) -> Result<T, Failure> {
    outcome.map_err(|reason| Failure::Refused { path: home.folder.clone(), reason: reason.to_string() })
}

/// The folder a collection of the config indexes, as text; empty for one that is no folder of this home.
fn folder_text(held: &Held, name: &str) -> String {
    let folder = held.config.collections.get(name).and_then(Source::folder);
    folder.map_or_default(|folder| folder.to_string_lossy().into_owned())
}

fn described(jobs: &Jobs, held: &Held, scope: &Scope) -> Described {
    let snapshot = scope.collection.snapshot();
    let parts = snapshot.parts();
    Described {
        name: scope.name.clone(),
        source: folder_text(held, &scope.name),
        documents: snapshot.manifest().documents,
        passages: parts.iter().map(|part| u64::from(part.dead.rows() - part.dead.count())).sum(),
        encoded: parts.iter().map(|part| u64::from(covered(&part.vectors))).sum(),
        fields: fields(&snapshot),
        syncing: jobs.phase(&scope.name),
        fault: None,
    }
}

fn built(home: &Home, options: &Options, read: (Config, Vec<u8>), before: Option<&Held>) -> Held {
    let (config, bytes) = read;
    let mut local = BTreeMap::new();
    for name in
        config.collections.iter().filter(|(_, source)| matches!(source, Source::Folder(_))).map(|(name, _)| name)
    {
        let kept = before.and_then(|before| before.local.get(name)?.as_ref().ok()).map(Arc::clone);
        let held = match kept {
            Some(held) => Ok(held),
            None => opened(home, &home.store(name)).map(Arc::new),
        };
        local.insert(name.clone(), held);
    }
    let same = before.filter(|before| before.config.model == config.model && before.config.worker == config.worker);
    let fresh = || Models::new(starter(home, options, &config), Arc::clone(&home.clock));
    let models = same.map_or_else(fresh, |before| Arc::clone(&before.models));
    Held { bytes, config, local, models, tried: home.clock.now() }
}

fn opened(home: &Home, store: &Path) -> Result<Local, String> {
    let lock = Lock::hold(store).map_err(told)?;
    let collection = Collection::open(Arc::clone(&home.files), Arc::clone(&home.clock), store);
    Ok(Local { collection: Arc::new(collection.map_err(told)?), _lock: lock })
}

fn starter(home: &Home, options: &Options, config: &Config) -> Option<Start> {
    let model = config.model.clone()?;
    let (files, clock) = (Arc::clone(&home.files), Arc::clone(&home.clock));
    let (program, worker) = (options.program.clone(), config.worker.clone());
    Some(Arc::new(move || {
        let package = Package::open(files.as_ref(), &model, Deadline::within(clock.as_ref(), LOADING));
        let package = package.map_err(told)?;
        let encoder: Arc<dyn Encoder> = match &worker {
            Some(remote) => {
                let (token, address) = remote.split_once('@').ok_or("write the worker as token@host:port")?;
                Arc::new(Worker::joined(address, token, &package, ANSWER)?)
            }
            None => Arc::new(Worker::start(&program, &package, ANSWER)?),
        };
        Ok(encoder)
    }))
}

fn faulty(held: &Held, name: &str, reason: &str) -> Described {
    let source = folder_text(held, name);
    Described { name: name.to_owned(), source, fault: Some(reason.to_owned()), ..Described::default() }
}

/// The rest of a pointer below the collection `name`, after the slash.
fn within<'a>(pointer: &'a str, name: &str) -> Option<&'a str> {
    pointer.strip_prefix(name)?.strip_prefix('/')
}

fn failed(name: &str, reason: &str) -> Synced {
    Synced { name: name.to_owned(), state: "failed".to_owned(), fault: Some(reason.to_owned()), ..Synced::default() }
}
