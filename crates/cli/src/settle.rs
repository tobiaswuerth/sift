use std::error::Error;
use std::path::{Path, PathBuf, absolute};
use std::sync::Arc;
use std::time::Duration;

use sift_encode::worker::Program;
use sift_engine::access::{Grant, Rights};
use sift_engine::calendar::machine_calendar;
use sift_engine::changes;
use sift_engine::config::{Config, Origin, Remote, Secret, check_name};
use sift_engine::door::{confide, vacated, withheld};
use sift_engine::engine::{Engine, Options};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home, standing};
use sift_engine::launcher::start_reader;
use sift_engine::reply::LeftUndone;
use sift_engine::starter::threaded;
use sift_model::formula::Purpose;
use sift_model::provided::PROVIDED;
use sift_sched::pool::{Naps, cores};
use sift_serve::far::HttpFar;
use sift_serve::host::{Doors, Host, check};
use sift_serve::identity::Renewal;
use sift_serve::wire::printed::Notice;
use sift_start::SEARCH_PATH;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;
use sift_sync::source::Source;

use crate::addresses::{check_address, check_far};
use crate::arguments::{Adding, Change, Elsewhere, TokenAdding, TokenCommand};
use crate::engines::{EngineMaker, TrialRunner, found_builder, run_builder};
use crate::graphics::{probed, probers};
use crate::home::check_unicode;
use crate::models::{Chosen, choose, choose_reader};
use crate::outcome::{Outcome, Telling};
use crate::vacancy::Vacancy;
use crate::watching::{Look, WATCHED_EVERY, screen};
use crate::words::say;

pub(crate) const DEADLINE: Duration = Duration::from_millis(100);
const OPENS_LATER: &str =
    "the engine that runs opens no other door before it ends: stop it, and the next one opens this door";
const CLOSES_LATER: &str = "the engine that runs keeps its door open until it ends";
const UPKEEP: Duration = Duration::from_secs(5);
const ADDED_ANEW: &str = "no: the name was added again meanwhile, and its store is in use";
const NONE_STORED: &str = "there was none: the collection was never synced here";
const NO_TOKEN: &str = "`--token` is empty: give the token that the other sift printed when it was made";
const NOT_HERE: &str = "a collection another sift serves keeps the dimensions that sift keeps: leave --dimensions out";

fn beside(name: &str) -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
}

fn options(deadline: Duration) -> Result<Options, Box<dyn Error>> {
    let (program, converter) = (beside("sift-model")?, beside("sift-convert")?);
    let program = Program { searched: std::env::var_os(SEARCH_PATH), ..Program::new(program) };
    let (starter, launcher) = (threaded(), Arc::new(start_reader));
    let (threads, calendar, naps) = (cores(), machine_calendar(), Naps::default());
    Ok(Options { program, converter, deadline, threads, starter, launcher, calendar, naps })
}

pub(crate) fn change(home: &Home, invoked: &str, change: Change) -> Result<Outcome, Box<dyn Error>> {
    let text = match change {
        Change::Remove { name } => {
            let kept = format!(
                "not yet: the running engine holds the home; run `{invoked} stop`, then delete {}, or add the name again",
                home.store(&name).display()
            );
            remove(home, &name, &kept)?
        }
        Change::Move { name, folder } => relocate(home, &name, folder, &format!("{invoked} sync {name}"))?,
        Change::Model { folder, elsewhere, none: _ } => {
            choose(home, Chosen { kind: Purpose::Embedding, package: folder, elsewhere }, PROVIDED)?
        }
        Change::Ranker { folder, elsewhere, none: _ } => {
            choose(home, Chosen { kind: Purpose::Ranking, package: folder, elsewhere }, PROVIDED)?
        }
        Change::Reader { folder, elsewhere, builder, none: _ } => {
            set_reader(home, folder, elsewhere, builder.as_deref())?
        }
        Change::Add(adding) => {
            let next = if adding.remote.is_some() {
                format!("{invoked} collections")
            } else {
                format!("{invoked} sync {}", adding.name)
            };
            add(home, adding, &next)?
        }
        Change::Door { listen, certificate, key, off: _ } => {
            let doorway = Doorway { listen, certificate, key };
            redoor(home, invoked, doorway)?
        }
    };
    Ok(Outcome::whole(text))
}

fn set_reader(
    home: &Home,
    folder: Option<PathBuf>,
    elsewhere: Elsewhere,
    builder: Option<&Path>,
) -> Result<String, Box<dyn Error>> {
    let (program, clock, said) = (beside("sift-model")?, home.clock.as_ref(), &mut std::io::stderr());
    let searched: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    let every = screen(said).drawn().then_some(WATCHED_EVERY);
    let inherited = std::env::var_os(SEARCH_PATH);
    let runner = TrialRunner { program: &program, home, searched: inherited.as_deref() };
    let mut maker = EngineMaker {
        probe: &|| probed(&probers(), clock),
        builder: &|| found_builder(home, builder, &searched),
        build: &|asked| run_builder(&program, asked, clock),
        measure: &runner,
        look: Look { said, every },
    };
    Ok(choose_reader(home, folder, elsewhere, &mut maker)?)
}

pub(crate) fn settings(home: &Home) -> Result<Outcome, Box<dyn Error>> {
    let file = home.folder.join(CONFIG);
    let held = sift_engine::settings::table::listed(&home.read()?);
    Ok(Outcome::whole(sift_serve::wire::printed::settings(&file.to_string_lossy(), &held)))
}

pub(crate) fn tokens(home: &Home, command: TokenCommand) -> Result<Outcome, Box<dyn Error>> {
    let telling = if matches!(command, TokenCommand::Add(_)) { Telling::Once } else { Telling::Sifts };
    let text = match command {
        TokenCommand::Add(adding) => added_token(home, adding)?,
        TokenCommand::List => sift_serve::wire::printed::token_list(&sift_engine::tokens::listed(home)?),
        TokenCommand::Withdraw { name } => {
            sift_engine::tokens::withdraw(home, &name)?;
            sift_serve::wire::printed::token_withdrawn(&name)
        }
    };
    Ok(Outcome { telling, ..Outcome::whole(text) })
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
        (Some(folder), None, None) => Ok(Origin::Folder(checked_folder(home, folder)?)),
        (None, Some(remote), Some(token)) => {
            check_far(&remote)?;
            if token.is_empty() {
                return Err(Fault::Refused(NO_TOKEN.to_owned()));
            }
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

pub fn add(home: &Home, adding: Adding, next: &str) -> Result<String, Fault> {
    let (name, dimensions) = (adding.name.clone(), adding.dimensions);
    check_name(&name)?;
    unheld(&home.read()?, &name)?;
    let origin = origin(home, adding)?;
    let from = shown(&origin);
    let vacancy = Vacancy::sought(home, &name, &origin)?;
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

fn shown(held: &Origin) -> String {
    match held {
        Origin::Folder(folder) => folder.to_string_lossy().into_owned(),
        Origin::Remote(remote) => format!("{} at {}", remote.collection, remote.address),
    }
}

pub fn remove(home: &Home, name: &str, kept: &str) -> Result<String, Fault> {
    changes::remove(home, name)?;
    let erased = match vacated(home) {
        Err(Failure::Owned(_)) if home.stores()?.iter().all(|store| store != name) => NONE_STORED,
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

fn checked_folder(home: &Home, folder: PathBuf) -> Result<PathBuf, Fault> {
    let folder = absolute(folder).map_err(Fault::refused)?;
    check_unicode(&folder)?;
    Folder::present(&folder)?;
    Folder::apart(&folder, &home.folder)?;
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

struct Doorway {
    listen: Option<String>,
    certificate: Option<PathBuf>,
    key: Option<PathBuf>,
}

fn redoor(home: &Home, invoked: &str, doorway: Doorway) -> Result<String, Fault> {
    let runs = withheld(home)?;
    let (verb, note) = match &doorway.listen {
        Some(_) if runs => (Some("stop"), Some(OPENS_LATER)),
        Some(_) => (Some("serve"), None),
        None if runs && home.read()?.listen.is_some() => (Some("stop"), Some(CLOSES_LATER)),
        None => (None, None),
    };
    let next = verb.map(|verb| format!("{invoked} {verb}"));
    let shown = changes::change(home, |config| open(home, config, doorway))?;
    Ok(shown.with("next", next.as_deref()).with("note", note).shown())
}

fn open(home: &Home, config: &mut Config, doorway: Doorway) -> Result<Notice, Fault> {
    if let Some(listen) = &doorway.listen {
        check_address(listen)?;
    }
    config.listen = doorway.listen;
    config.certificate = doorway.certificate.map(absolute).transpose().map_err(Fault::refused)?;
    config.key = doorway.key.map(absolute).transpose().map_err(Fault::refused)?;
    check(home, config)?;
    let speaks = config.listen.as_ref().map(|_| if config.certificate.is_some() { "TLS" } else { "plain HTTP" });
    Ok(Notice::new().with("listen", config.listen.as_deref()).with("speaks", speaks))
}

#[must_use]
pub fn until_idle(span: Option<Duration>, idle: Duration) -> Duration {
    span.map_or(UPKEEP, |span| span.saturating_sub(idle).min(UPKEEP))
}

#[must_use]
pub fn ended(engine: &Engine, idle: Option<Duration>, doors: Doors) -> bool {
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

fn unopened(home: &Home, engine: Arc<Engine>, called: Option<Duration>, fault: Fault) -> Fault {
    drop(engine);
    if let Some(Err(unnoted)) = called.map(|_| confide(home, &fault.to_string())) {
        say(&unnoted.to_string());
    }
    fault
}

fn unfinished(left: LeftUndone, invoked: &str) -> Option<String> {
    match left {
        LeftUndone::Nothing => None,
        LeftUndone::Pages => Some(format!("pages were still being read: `{invoked} sync` goes on with them")),
        LeftUndone::Sync => Some(format!("a sync was still running: `{invoked} sync` finishes it")),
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
    let mut host = match Host::open(&engine) {
        Ok(host) => host,
        Err(fault) => return Err(unopened(home, engine, idle, fault).into()),
    };
    let network = host.network().map_or_else(|| "closed".to_owned(), |address| address.to_string());
    let folder = home.folder.display();
    say(&format!("serving {folder}; network door {network}; stop with `{invoked} stop`"));
    let mut upkeep = Upkeep { renewal: host.renewal(), told: None };
    let served = host.serve_until(&mut |doors| {
        upkeep.renew();
        ended(&engine, idle, doors)
    });
    let shut = host.close();
    let closed = engine.close();
    let left = served.and(shut).and(closed)?;
    let note = unfinished(left, invoked);
    let notice = Notice::new().with("stopped", Some(&folder.to_string())).with("note", note.as_deref());
    Ok(Outcome::whole(notice.shown()))
}
