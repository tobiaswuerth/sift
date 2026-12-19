use std::error::Error;
use std::ffi::OsString;
use std::path::{PathBuf, absolute};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::worker::Program;
use sift_engine::call::Call;
use sift_engine::config::{Config, Origin, Remote, WorkerAt, check_name};
use sift_engine::engine::{Engine, Options};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::model::MODEL_LOADING;
use sift_engine::starter::threaded;
use sift_model::published::Published;
use sift_sched::pool::cores;
use sift_serve::client::Caller;
use sift_serve::far::HttpFar;
use sift_serve::host::Host;
use sift_serve::token::token;
use sift_serve::wire::printed::{Notice, shown};
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;

use crate::arguments::{Adding, Change};
use crate::outcome::Outcome;
use crate::start::starter;
use crate::words::say;

pub(crate) const DEADLINE: Duration = Duration::from_millis(100);
const UPKEEP: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
enum Role {
    Encoder,
    Ranker,
}

struct Fitting {
    folder: PathBuf,
    width: u32,
}

pub(crate) fn home_folder(given: Option<PathBuf>) -> Result<PathBuf, Box<dyn Error>> {
    let set = std::env::var_os("SIFT4_HOME").filter(|value| !value.is_empty()).map(PathBuf::from);
    let fallback = data_folder().filter(|data| data.is_absolute()).map(|data| data.join("sift4"));
    let folder = given.or(set).or(fallback).ok_or("no home folder is known: give --home or set SIFT4_HOME")?;
    Ok(absolute(folder)?)
}

#[cfg(windows)]
fn data_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(not(windows))]
fn data_folder() -> Option<PathBuf> {
    let shared = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"));
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or(shared)
}

fn libraries() -> Result<Option<OsString>, std::env::JoinPathsError> {
    let Some(toolkit) = std::env::var_os("CUDA_PATH").map(PathBuf::from) else { return Ok(None) };
    let held = std::env::var_os("PATH");
    let folders = [toolkit.join("bin").join("x64"), toolkit.join("bin")].into_iter();
    std::env::join_paths(folders.chain(held.iter().flat_map(std::env::split_paths))).map(Some)
}

fn options(deadline: Duration) -> Result<Options, Box<dyn Error>> {
    let path = std::env::current_exe()?.with_file_name(format!("sift-model{}", std::env::consts::EXE_SUFFIX));
    Ok(Options { program: Program { path, libraries: libraries()? }, deadline, threads: cores(), starter: threaded() })
}

pub(crate) fn change(home: &Home, change: Change) -> Result<Outcome, Box<dyn Error>> {
    let text = match change {
        Change::Remove { name } => remove(home, &name)?,
        Change::Model { folder, worker, none } => {
            let fitting = folder.filter(|_| !none).map(|folder| fitting(home, folder, Role::Encoder)).transpose()?;
            let worker = worker.as_deref().map(WorkerAt::parse).transpose()?;
            home.change(|config| Ok(modelled(config, fitting, worker)))?
        }
        Change::Ranker { folder, worker } => {
            let fitting = folder.map(|folder| fitting(home, folder, Role::Ranker)).transpose()?;
            let worker = worker.as_deref().map(WorkerAt::parse).transpose()?;
            home.change(|config| Ok(ranked(config, fitting, worker)))?
        }
        Change::Add(adding) => home.change(|config| add(home, config, adding))?,
        Change::Door { listen, off } => home.change(|config| open(config, listen.filter(|_| !off)))?,
    };
    Ok(Outcome::whole(text))
}

fn add(home: &Home, config: &mut Config, adding: Adding) -> Result<String, Fault> {
    let name = adding.name;
    check_name(&name)?;
    if config.collections.contains_key(&name) {
        return Err(Fault::Refused(format!(
            "a collection `{name}` exists already: remove it first, or pick another name"
        )));
    }
    let origin = match (adding.folder, adding.remote, adding.token) {
        (Some(folder), None, None) if adding.collection.is_none() => {
            let folder = absolute(folder).map_err(Fault::refused)?;
            Folder::present(&folder)?;
            Folder::apart(&folder, &home.folder)?;
            Origin::Folder(folder)
        }
        (None, Some(remote), Some(token)) => {
            address(&remote)?;
            let collection = adding.collection.unwrap_or_else(|| name.clone());
            check_name(&collection)?;
            Origin::Remote(Remote { address: remote, token, collection })
        }
        _ => return Err(Fault::Refused("give a FOLDER, or --remote HOST:PORT with --token TOKEN".to_owned())),
    };
    if home.stores()?.contains(&name) {
        clear(home, &name)?;
    }
    let from = match &origin {
        Origin::Folder(folder) => folder.to_string_lossy().into_owned(),
        Origin::Remote(remote) => format!("{} at {}", remote.collection, remote.address),
    };
    let next = format!("sift sync {name}");
    config.collections.insert(name.clone(), origin);
    Ok(Notice::new().with("added", Some(&name)).with("source", Some(&from)).with("next", Some(&next)).shown())
}

fn remove(home: &Home, name: &str) -> Result<String, Fault> {
    home.change(|config| {
        let known = config.collections.remove(name);
        known.map(drop).ok_or_else(|| Fault::Refused(format!("there is no collection `{name}`")))
    })?;
    let erased = match Lock::hold(&home.folder) {
        Err(Failure::Owned(_)) => "when the running engine starts next",
        held => {
            let _lock = held?;
            home.erase(name)?;
            "now"
        }
    };
    Ok(Notice::new().with("removed", Some(name)).with("store_erased", Some(erased)).shown())
}

fn clear(home: &Home, name: &str) -> Result<(), Fault> {
    match Lock::hold(&home.folder) {
        Err(Failure::Owned(_)) => Err(Fault::Refused(format!(
            "the store of a collection `{name}` removed earlier is still held by the running engine: run `sift stop` \
             first, or pick another name"
        ))),
        held => {
            let _lock = held?;
            home.erase(name)
        }
    }
}

fn fitting(home: &Home, folder: PathBuf, role: Role) -> Result<Fitting, Fault> {
    let folder = absolute(folder).map_err(Fault::refused)?;
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let package = Published::open(home.files.as_ref(), &folder, deadline)?;
    match (package.recipe.ranks, role) {
        (true, Role::Encoder) => {
            Err(Fault::Refused("this model ranks and does not encode: set it with `sift ranker FOLDER`".to_owned()))
        }
        (false, Role::Ranker) => {
            Err(Fault::Refused("this model encodes and does not rank: set it with `sift model FOLDER`".to_owned()))
        }
        _ => Ok(Fitting { folder, width: package.recipe.width }),
    }
}

fn modelled(config: &mut Config, fitting: Option<Fitting>, worker: Option<WorkerAt>) -> String {
    let Some(Fitting { folder, width }) = fitting else {
        config.model = None;
        config.worker = None;
        return Notice::new().with("model", None).shown();
    };
    let (shown, width) = (folder.to_string_lossy().into_owned(), width.to_string());
    let address = worker.as_ref().map(|worker| worker.address.clone());
    config.model = Some(folder);
    config.worker = worker;
    Notice::new().with("model", Some(&shown)).with("width", Some(&width)).with("worker", address.as_deref()).shown()
}

fn ranked(config: &mut Config, fitting: Option<Fitting>, worker: Option<WorkerAt>) -> String {
    let worker = worker.filter(|_| fitting.is_some());
    let named = fitting.as_ref().map(|fitting| fitting.folder.to_string_lossy().into_owned());
    let address = worker.as_ref().map(|worker| worker.address.clone());
    config.ranker = fitting.map(|fitting| fitting.folder);
    config.ranker_worker = worker;
    Notice::new().with("ranker", named.as_deref()).with("worker", address.as_deref()).shown()
}

fn address(given: &str) -> Result<(), Fault> {
    let unreadable =
        |cause: &str| Fault::Refused(format!("`{given}` is no address: write HOST:PORT, as 127.0.0.1:7461{cause}"));
    let (_, port) = given.rsplit_once(':').filter(|(host, _)| !host.is_empty()).ok_or_else(|| unreadable(""))?;
    port.parse::<u16>().map(drop).map_err(|error| unreadable(&format!(" ({error})")))
}

fn open(config: &mut Config, listen: Option<String>) -> Result<String, Fault> {
    match listen {
        None => {
            config.listen = None;
            config.token = None;
        }
        Some(listen) => {
            address(&listen)?;
            config.listen = Some(listen);
            config.token = Some(config.token.take().map_or_else(token, Ok)?);
        }
    }
    let next = config.listen.is_some().then_some("restart `sift serve` to open it");
    Ok(Notice::new()
        .with("listen", config.listen.as_deref())
        .with("token", config.token.as_deref())
        .with("next", next)
        .shown())
}

#[must_use]
pub fn until_idle(span: Option<Duration>, idle: Duration) -> Duration {
    span.map_or(UPKEEP, |span| span.saturating_sub(idle).min(UPKEEP))
}

fn continuing(engine: &Engine, idle: Option<Duration>) -> bool {
    engine.rest();
    !engine.halt().asked(until_idle(idle, engine.idle())) && idle.is_none_or(|idle| engine.idle() < idle)
}

pub(crate) fn serve(home: &Home, idle: Option<Duration>, deadline: Duration) -> Result<Outcome, Box<dyn Error>> {
    let far = Arc::new(HttpFar);
    let engine = Arc::new(Engine::open(home.clone(), options(deadline)?, far)?);
    let host = Host::open(&engine)?;
    let network = host.network().map_or_else(|| "closed".to_owned(), |address| address.to_string());
    let folder = home.folder.display();
    say(&format!("serving {folder}; network door {network}; stop with `sift stop`"));
    while continuing(&engine, idle) {}
    host.close()?;
    Ok(Outcome::whole(Notice::new().with("stopped", Some(&folder.to_string())).shown()))
}

pub(crate) fn stop(home: Home) -> Result<Outcome, Box<dyn Error>> {
    let folder = home.folder.display().to_string();
    let caller = Caller::new(home, starter()?);
    let absent =
        || Notice::new().with("stopping", None).with("why", Some(&format!("no engine runs for {folder}"))).shown();
    Ok(Outcome::whole(caller.reach(&Call::Stop)?.map_or_else(absent, |reply| shown(&reply))))
}
