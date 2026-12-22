use std::error::Error;
use std::io::IsTerminal;
use std::path::{PathBuf, absolute};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::worker::{Program, WorkerDevice};
use sift_engine::access::{Grant, Rights};
use sift_engine::call::Call;
use sift_engine::changes;
use sift_engine::config::{Config, Origin, Remote, Secret, WorkerAt, check_name};
use sift_engine::engine::{Engine, Options};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home, standing, stored_source};
use sift_engine::model::MODEL_LOADING;
use sift_engine::starter::threaded;
use sift_fetch::https::secure;
use sift_fetch::progress::{ProgressLines, Screen};
use sift_model::formula::Purpose;
use sift_model::offered::PROVIDED;
use sift_model::package::{Package, Trust};
use sift_sched::pool::cores;
use sift_serve::client::Caller;
use sift_serve::far::HttpFar;
use sift_serve::host::{Doors, Host, check};
use sift_serve::identity::Renewal;
use sift_serve::wire::printed::{Notice, shown};
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;
use sift_sync::source::Source;

use crate::arguments::{Adding, Change, TokenAdding, TokenCommand};
use crate::named::{Offering, package};
use crate::outcome::Outcome;
use crate::start::starter;
use crate::words::say;

pub(crate) const DEADLINE: Duration = Duration::from_millis(100);
const UPKEEP: Duration = Duration::from_secs(5);
const NOT_HERE: &str = "a collection another sift serves keeps the dimensions that sift keeps: leave --dimensions out";
const KEPT: &str = "not yet: the running engine holds the home; run `sift stop`, then delete the folder or add the \
                    name again";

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

fn options(deadline: Duration) -> Result<Options, Box<dyn Error>> {
    let exe = std::env::current_exe()?;
    let program = exe.with_file_name(format!("sift-model{}", std::env::consts::EXE_SUFFIX));
    let converter = exe.with_file_name(format!("sift-convert{}", std::env::consts::EXE_SUFFIX));
    let program = Program { path: program, runtime: None, device: WorkerDevice::Auto };
    Ok(Options { program, converter, deadline, threads: cores(), starter: threaded() })
}

pub(crate) fn change(home: &Home, change: Change) -> Result<Outcome, Box<dyn Error>> {
    let stderr = std::io::stderr();
    let screen = if stderr.is_terminal() { Screen::Terminal } else { Screen::Pipe };
    let mut lines = ProgressLines::new(stderr.lock(), screen);
    change_with(home, change, &mut Offering { entries: PROVIDED, dial: &secure, onlooker: &mut lines })
}

fn change_with(home: &Home, change: Change, offering: &mut Offering<'_>) -> Result<Outcome, Box<dyn Error>> {
    let text = match change {
        Change::Remove { name } => remove(home, &name)?,
        Change::Move { name, folder } => relocate(home, &name, folder)?,
        Change::Model { folder, worker, none } => {
            let asked = folder.filter(|_| !none).map(|folder| package(home, folder, Purpose::Embedding, offering));
            let fitting = asked.transpose()?.map(|found| fitting(home, found, Role::Encoder)).transpose()?;
            let worker = worker.as_deref().map(WorkerAt::parse).transpose()?;
            changes::change(home, |config| Ok(modelled(config, fitting, worker)))?
        }
        Change::Ranker { folder, worker } => {
            let asked = folder.map(|folder| package(home, folder, Purpose::Ranking, offering));
            let fitting = asked.transpose()?.map(|found| fitting(home, found, Role::Ranker)).transpose()?;
            let worker = worker.as_deref().map(WorkerAt::parse).transpose()?;
            changes::change(home, |config| Ok(ranked(config, fitting, worker)))?
        }
        Change::Add(adding) => changes::change(home, |config| add(home, config, adding))?,
        Change::Door { listen, certificate, key, off } => {
            let doorway = Doorway { listen: listen.filter(|_| !off), certificate, key };
            changes::change(home, |config| open(home, config, doorway))?
        }
    };
    Ok(Outcome::whole(text))
}

pub(crate) fn settings(home: &Home) -> Result<Outcome, Box<dyn Error>> {
    let file = home.folder.join(CONFIG);
    let held = sift_engine::settings::table::listed(&home.read()?);
    Ok(Outcome::whole(sift_serve::wire::printed::settings(&file.to_string_lossy(), &held)))
}

pub(crate) fn tokens(home: &Home, command: TokenCommand) -> Result<Outcome, Box<dyn Error>> {
    let text = match command {
        TokenCommand::Add(adding) => added_token(home, adding)?,
        TokenCommand::List => sift_serve::wire::printed::token_list(&sift_engine::tokens::listed(home)?),
        TokenCommand::Withdraw { name } => {
            sift_engine::tokens::withdraw(home, &name)?;
            sift_serve::wire::printed::token_withdrawn(&name)
        }
    };
    Ok(Outcome::whole(text))
}

fn added_token(home: &Home, adding: TokenAdding) -> Result<String, Fault> {
    let collections: Vec<String> = adding.given.into_iter().chain(adding.flagged).collect();
    let grant = Grant::new(collections, Rights { sync: adding.sync })?;
    let minted = sift_engine::tokens::add(home, &adding.name, grant)?;
    Ok(sift_serve::wire::printed::token_added(&adding.name, &minted))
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
        (Some(folder), None, None) if adding.collection.is_none() && adding.certificate.is_none() => {
            let folder = absolute(folder).map_err(Fault::refused)?;
            Folder::present(&folder)?;
            Folder::apart(&folder, &home.folder)?;
            Origin::Folder(folder)
        }
        (None, Some(remote), Some(token)) => {
            address(&remote)?;
            let collection = adding.collection.unwrap_or_else(|| name.clone());
            check_name(&collection)?;
            let certificate = adding.certificate.map(absolute).transpose().map_err(Fault::refused)?;
            let remote = Remote { address: remote, token: Secret::new(token), collection, certificate };
            HttpFar::new(home).trusted(&remote)?;
            Origin::Remote(remote)
        }
        _ => return Err(Fault::Refused("give a FOLDER, or --remote HOST:PORT with --token TOKEN".to_owned())),
    };
    if home.stores()?.contains(&name) && !reused(home, &name, &origin)? {
        clear(home, &name)?;
    }
    let from = match &origin {
        Origin::Folder(folder) => folder.to_string_lossy().into_owned(),
        Origin::Remote(remote) => format!("{} at {}", remote.collection, remote.address),
    };
    let next = format!("sift sync {name}");
    let kept = sized(config, &name, &origin, adding.dimensions)?;
    config.collections.insert(name.clone(), origin);
    let notice = Notice::new().with("added", Some(&name)).with("source", Some(&from));
    Ok(notice.with("dimensions", kept.as_deref()).with("next", Some(&next)).shown())
}

fn sized(config: &mut Config, name: &str, origin: &Origin, asked: Option<u32>) -> Result<Option<String>, Fault> {
    config.dimensions.remove(name);
    let Some(kept) = asked else { return Ok(None) };
    if matches!(origin, Origin::Remote(_)) {
        return Err(Fault::Refused(NOT_HERE.to_owned()));
    }
    config.dimensions.insert(name.to_owned(), kept);
    Ok(Some(kept.to_string()))
}

fn reused(home: &Home, name: &str, origin: &Origin) -> Result<bool, Fault> {
    let Origin::Folder(folder) = origin else { return Ok(false) };
    let source = folder.to_string_lossy().into_owned();
    Ok(stored_source(home, name)? == Some(source))
}

fn remove(home: &Home, name: &str) -> Result<String, Fault> {
    changes::change(home, |config| {
        let known = config.collections.remove(name);
        config.dimensions.remove(name);
        known.map(drop).ok_or_else(|| Fault::Refused(format!("there is no collection `{name}`")))
    })?;
    let erased = match Lock::hold(&home.folder) {
        Err(Failure::Owned(_)) => KEPT,
        held => {
            let _lock = held?;
            home.erase(name)?;
            "now"
        }
    };
    Ok(Notice::new().with("removed", Some(name)).with("store_erased", Some(erased)).shown())
}

fn relocate(home: &Home, name: &str, folder: PathBuf) -> Result<String, Fault> {
    check_name(name)?;
    ensure_local(home, name)?;
    let folder = checked_folder(home, folder)?;
    let source = folder.to_string_lossy().into_owned();
    let _held = vacant_home(home, name)?;
    let next = format!("sift sync {name}");
    let notice = changes::change(home, |config| {
        config.retarget(name, &folder)?;
        Ok(Notice::new().with("moved", Some(name)).with("source", Some(&source)).with("next", Some(&next)).shown())
    })?;
    Ok(notice)
}

fn ensure_local(home: &Home, name: &str) -> Result<(), Fault> {
    let config = home.read()?;
    match config.collections.get(name) {
        Some(Origin::Folder(_)) => Ok(()),
        Some(Origin::Remote(_)) => Err(Fault::Refused(format!(
            "the collection `{name}` has a remote source: move changes a folder source only"
        ))),
        None => Err(Fault::Refused(format!("there is no collection `{name}`"))),
    }
}

fn checked_folder(home: &Home, folder: PathBuf) -> Result<PathBuf, Fault> {
    let folder = absolute(folder).map_err(Fault::refused)?;
    Folder::present(&folder)?;
    Folder::apart(&folder, &home.folder)?;
    Folder::new(folder.clone()).list("")?;
    Ok(folder)
}

fn vacant_home(home: &Home, name: &str) -> Result<Lock, Fault> {
    match Lock::hold(&home.folder) {
        Err(Failure::Owned(_)) => Err(Fault::Refused(format!(
            "a sync of the collection `{name}` may be running: the engine holds the home; run `sift stop`, then \
             move it"
        ))),
        held => Ok(held?),
    }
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
    let deadline = Deadline::within(home.clock.as_ref(), MODEL_LOADING);
    let package = Package::open(home.files.as_ref(), &folder, Trust::Contents, deadline)?;
    let ranks = package.formula().kind == Purpose::Ranking;
    match (ranks, role) {
        (true, Role::Encoder) => {
            Err(Fault::Refused("this model ranks and does not encode: set it with `sift ranker FOLDER`".to_owned()))
        }
        (false, Role::Ranker) => {
            Err(Fault::Refused("this model encodes and does not rank: set it with `sift model FOLDER`".to_owned()))
        }
        _ => Ok(Fitting { folder, width: package.formula().width }),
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

struct Doorway {
    listen: Option<String>,
    certificate: Option<PathBuf>,
    key: Option<PathBuf>,
}

fn open(home: &Home, config: &mut Config, doorway: Doorway) -> Result<String, Fault> {
    if let Some(listen) = &doorway.listen {
        address(listen)?;
    }
    config.listen = doorway.listen;
    config.certificate = doorway.certificate.map(absolute).transpose().map_err(Fault::refused)?;
    config.key = doorway.key.map(absolute).transpose().map_err(Fault::refused)?;
    check(home, config)?;
    let next = config.listen.is_some().then_some("restart `sift serve` to open it");
    let speaks = config.listen.as_ref().map(|_| if config.certificate.is_some() { "TLS" } else { "plain HTTP" });
    let notice = Notice::new().with("listen", config.listen.as_deref()).with("speaks", speaks);
    Ok(notice.with("next", next).shown())
}

#[must_use]
pub fn until_idle(span: Option<Duration>, idle: Duration) -> Duration {
    span.map_or(UPKEEP, |span| span.saturating_sub(idle).min(UPKEEP))
}

fn ended(engine: &Engine, idle: Option<Duration>, doors: Doors) -> bool {
    let wait = match doors {
        Doors::Open => {
            engine.rest();
            until_idle(idle, engine.idle())
        }
        Doors::Paused => Duration::ZERO,
    };
    engine.halt().asked(wait) || engine.idle() >= idle.unwrap_or(Duration::MAX)
}

struct Upkeep {
    renewal: Option<Renewal>,
    told: Option<Fault>,
}

impl Upkeep {
    fn renew(&mut self) {
        let fault = self.renewal.as_ref().and_then(|renewal| renewal.renew().err());
        if let Some(fault) = fault.as_ref().filter(|fault| self.told.as_ref() != Some(*fault)) {
            say(&format!("{fault}; the network door goes on showing the certificate it read before"));
        }
        self.told = fault;
    }
}

pub(crate) fn serve(home: &Home, idle: Option<Duration>, deadline: Duration) -> Result<Outcome, Box<dyn Error>> {
    let far = Arc::new(HttpFar::new(home));
    if let Some(fault) = &standing(home)?.fault {
        say(fault);
    }
    let engine = Arc::new(Engine::open(home.clone(), options(deadline)?, far)?);
    let mut host = Host::open(&engine)?;
    let network = host.network().map_or_else(|| "closed".to_owned(), |address| address.to_string());
    let folder = home.folder.display();
    say(&format!("serving {folder}; network door {network}; stop with `sift stop`"));
    let mut upkeep = Upkeep { renewal: host.renewal(), told: None };
    host.serve_until(&mut |doors| {
        upkeep.renew();
        ended(&engine, idle, doors)
    })?;
    host.close()?;
    engine.close()?;
    Ok(Outcome::whole(Notice::new().with("stopped", Some(&folder.to_string())).shown()))
}

pub(crate) fn stop(home: Home) -> Result<Outcome, Box<dyn Error>> {
    let folder = home.folder.display().to_string();
    let caller = Caller::new(home, starter()?);
    let absent =
        || Notice::new().with("stopping", None).with("why", Some(&format!("no engine runs for {folder}"))).shown();
    Ok(Outcome::whole(caller.reach(&Call::Stop)?.map_or_else(absent, |reply| shown(&reply))))
}
