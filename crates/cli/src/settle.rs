use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf, absolute};
use std::sync::Arc;
use std::time::Duration;

use sift_encode::worker::Program;
use sift_engine::access::{Grant, Rights};
use sift_engine::calendar::machine_calendar;
use sift_engine::changes;
use sift_engine::config::{Config, Origin, Remote, Secret, check_name};
use sift_engine::door::vacated;
use sift_engine::engine::{Engine, Options};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home, standing};
use sift_engine::starter::threaded;
use sift_model::formula::Purpose;
use sift_model::provided::PROVIDED;
use sift_sched::pool::cores;
use sift_serve::far::HttpFar;
use sift_serve::host::{Doors, Host, check};
use sift_serve::identity::Renewal;
use sift_serve::wire::printed::Notice;
use sift_start::SEARCH_PATH;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;
use sift_sync::source::Source;

use crate::arguments::{Adding, Change, TokenAdding, TokenCommand};
use crate::models::{Chosen, choose};
use crate::outcome::Outcome;
use crate::vacancy::Vacancy;
use crate::words::say;

pub(crate) const DEADLINE: Duration = Duration::from_millis(100);
const UPKEEP: Duration = Duration::from_secs(5);
const ADDED_ANEW: &str = "no: the name was added again meanwhile, and its store is in use";
const NOT_HERE: &str = "a collection another sift serves keeps the dimensions that sift keeps: leave --dimensions out";

fn options(deadline: Duration) -> Result<Options, Box<dyn Error>> {
    let exe = std::env::current_exe()?;
    let program = exe.with_file_name(format!("sift-model{}", std::env::consts::EXE_SUFFIX));
    let converter = exe.with_file_name(format!("sift-convert{}", std::env::consts::EXE_SUFFIX));
    let program = Program { searched: std::env::var_os(SEARCH_PATH), ..Program::new(program) };
    Ok(Options { program, converter, deadline, threads: cores(), starter: threaded(), calendar: machine_calendar() })
}

pub(crate) fn change(home: &Home, invoked: &str, change: Change) -> Result<Outcome, Box<dyn Error>> {
    let text = match change {
        Change::Remove { name } => {
            let kept = format!(
                "not yet: the running engine holds the home; run `{invoked} stop`, then delete the folder or add the \
                 name again"
            );
            remove(home, &name, &kept)?
        }
        Change::Move { name, folder } => relocate(home, &name, folder, &format!("{invoked} sync {name}"))?,
        Change::Model { folder, worker, none } => {
            choose(home, Chosen { kind: Purpose::Embedding, package: folder.filter(|_| !none), worker }, PROVIDED)?
        }
        Change::Ranker { folder, worker } => {
            choose(home, Chosen { kind: Purpose::Ranking, package: folder, worker }, PROVIDED)?
        }
        Change::Add(adding) => {
            let next = format!("{invoked} sync {}", adding.name);
            add(home, adding, &next)?
        }
        Change::Door { listen, certificate, key, off } => {
            let doorway = Doorway { listen: listen.filter(|_| !off), certificate, key };
            let next = format!("restart `{invoked} serve` to open it");
            changes::change(home, |config| open(home, config, doorway, &next))?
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

fn unheld(config: &Config, name: &str) -> Result<(), Fault> {
    if config.collections.contains_key(name) {
        return Err(Fault::Refused(format!(
            "a collection `{name}` exists already: remove it first, or pick another name"
        )));
    }
    Ok(())
}

fn origin(home: &Home, adding: Adding) -> Result<Origin, Fault> {
    match (adding.folder, adding.remote, adding.token) {
        (Some(folder), None, None) if adding.collection.is_none() && adding.certificate.is_none() => {
            Ok(Origin::Folder(local(home, folder)?))
        }
        (None, Some(remote), Some(token)) => {
            address(&remote)?;
            let collection = adding.collection.unwrap_or(adding.name);
            check_name(&collection)?;
            let certificate = adding.certificate.map(absolute).transpose().map_err(Fault::refused)?;
            let remote = Remote { address: remote, token: Secret::new(token), collection, certificate };
            HttpFar::new(home).trusted(&remote)?;
            if adding.dimensions.is_some() {
                return Err(Fault::Refused(NOT_HERE.to_owned()));
            }
            Ok(Origin::Remote(remote))
        }
        _ => Err(Fault::Refused("give a FOLDER, or --remote HOST:PORT with --token TOKEN".to_owned())),
    }
}

fn add(home: &Home, adding: Adding, next: &str) -> Result<String, Fault> {
    let (name, dimensions) = (adding.name.clone(), adding.dimensions);
    check_name(&name)?;
    unheld(&home.read()?, &name)?;
    let origin = origin(home, adding)?;
    let from = shown(&origin);
    let vacancy = Vacancy::sought(home, &BTreeMap::from([(name.clone(), origin.clone())]))?;
    changes::change(home, |config| {
        unheld(config, &name)?;
        vacancy.enter(config, &name, origin)?;
        config.dimensions.extend(dimensions.map(|kept| (name.clone(), kept)));
        Ok(())
    })?;
    let kept = dimensions.map(|kept| kept.to_string());
    let notice = Notice::new().with("added", Some(&name)).with("source", Some(&from));
    Ok(notice.with("dimensions", kept.as_deref()).with("next", Some(next)).shown())
}

pub(crate) fn kept(config: &Config, name: &str, folder: &Path) -> Result<bool, Fault> {
    match config.collections.get(name) {
        None => Ok(false),
        Some(Origin::Folder(held)) if Folder::same(held, folder) => Ok(true),
        Some(_) => Err(Fault::Refused(format!(
            "the collection `{name}` holds another folder: point it there with `sift move {name} FOLDER`, or pick \
             another name"
        ))),
    }
}

pub(crate) fn shown(held: &Origin) -> String {
    match held {
        Origin::Folder(folder) => folder.to_string_lossy().into_owned(),
        Origin::Remote(remote) => format!("{} at {}", remote.collection, remote.address),
    }
}

pub fn remove(home: &Home, name: &str, kept: &str) -> Result<String, Fault> {
    changes::change(home, |config| {
        let known = config.collections.remove(name);
        config.dimensions.remove(name);
        known.map(drop).ok_or_else(|| Fault::Refused(format!("there is no collection `{name}`")))
    })?;
    let erased = match vacated(home) {
        Err(Failure::Owned(_)) => kept,
        held => {
            let _lock = held?;
            changes::change(home, |config| {
                if config.collections.contains_key(name) {
                    return Ok(ADDED_ANEW);
                }
                home.erase(name)?;
                Ok("now")
            })?
        }
    };
    Ok(Notice::new().with("removed", Some(name)).with("store_erased", Some(erased)).shown())
}

fn relocate(home: &Home, name: &str, folder: PathBuf, next: &str) -> Result<String, Fault> {
    check_name(name)?;
    ensure_local(home, name)?;
    let folder = checked_folder(home, folder)?;
    let source = folder.to_string_lossy().into_owned();
    let _held = vacant_home(home, name)?;
    let notice = changes::change(home, |config| {
        config.retarget(name, &folder)?;
        Ok(Notice::new().with("moved", Some(name)).with("source", Some(&source)).with("next", Some(next)).shown())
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

pub(crate) fn local(home: &Home, folder: PathBuf) -> Result<PathBuf, Fault> {
    let folder = absolute(folder).map_err(Fault::refused)?;
    Folder::present(&folder)?;
    Folder::apart(&folder, &home.folder)?;
    Ok(folder)
}

fn checked_folder(home: &Home, folder: PathBuf) -> Result<PathBuf, Fault> {
    let folder = local(home, folder)?;
    Folder::new(folder.clone()).list("")?;
    Ok(folder)
}

fn vacant_home(home: &Home, name: &str) -> Result<Lock, Fault> {
    match vacated(home) {
        Err(Failure::Owned(_)) => Err(Fault::Refused(format!(
            "a sync of the collection `{name}` may be running: the engine holds the home; run `sift stop`, then \
             move it"
        ))),
        held => Ok(held?),
    }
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

fn open(home: &Home, config: &mut Config, doorway: Doorway, next: &str) -> Result<String, Fault> {
    if let Some(listen) = &doorway.listen {
        address(listen)?;
    }
    config.listen = doorway.listen;
    config.certificate = doorway.certificate.map(absolute).transpose().map_err(Fault::refused)?;
    config.key = doorway.key.map(absolute).transpose().map_err(Fault::refused)?;
    check(home, config)?;
    let next = config.listen.is_some().then_some(next);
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

pub(crate) fn serve(
    home: &Home,
    invoked: &str,
    idle: Option<Duration>,
    deadline: Duration,
) -> Result<Outcome, Box<dyn Error>> {
    let far = Arc::new(HttpFar::new(home));
    if let Some(fault) = &standing(home)?.fault {
        say(fault);
    }
    let engine = Arc::new(Engine::open(home.clone(), options(deadline)?, far)?);
    let mut host = Host::open(&engine)?;
    let network = host.network().map_or_else(|| "closed".to_owned(), |address| address.to_string());
    let folder = home.folder.display();
    say(&format!("serving {folder}; network door {network}; stop with `{invoked} stop`"));
    let mut upkeep = Upkeep { renewal: host.renewal(), told: None };
    host.serve_until(&mut |doors| {
        upkeep.renew();
        ended(&engine, idle, doors)
    })?;
    host.close()?;
    engine.close()?;
    Ok(Outcome::whole(Notice::new().with("stopped", Some(&folder.to_string())).shown()))
}
